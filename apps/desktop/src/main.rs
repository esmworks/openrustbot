//! The OpenRustBot desktop app: one chat with a server, drawn by `session-view`.
//!
//! A background thread keeps the server connection (`client::connect`) and hands events to the window
//! through `inbox`, waking it. The window applies them to a `client::ChatStore` and draws the store as a
//! `session-view` transcript (`transcript`): that function is the only place that knows both shapes.
//!
//! Server: with `OPENRUSTBOT_URL`, that server, its key from `OPENRUSTBOT_ACCESS_KEY` or the `access-key` file in
//! `OPENRUSTBOT_DATA_DIR`. Without it, the server last opened from the list of servers (`servers`), or local mode:
//! the server running on the data folder (`OPENRUSTBOT_DATA_DIR`, else the platform's app data folder) is joined,
//! or `openrustbot-server` next to this program (`OPENRUSTBOT_SERVER_BIN`) is started there as a process of its
//! own; quitting the app stops a server the desktop app started (also before it was reopened), never one started
//! by hand. Moving to another server from the list makes the window anew on it.
//!
//! The window has three columns (`shell`): the bots by group on the left, the chat with its header in the middle and
//! the open bot's panel on the right; ⌘K finds a chat by its title or its bot's name. Files come with a message
//! through the composer's attach button, a paste or a drop on the chat. "Düzenle" on the panel opens the bot's full
//! panel and the gear the app's settings (`panels`).
//!
//! Headless check: `--snap out.png --settle --send "text"` sends one message and captures once the answer
//! is saved; `--chat <title>` shows that chat first, `--attach <file>` sends that file with the message, `--finder`
//! presses ⌘K (`--finder-text <words>` writes them in it and waits for the messages found), `--open settings`, `--open settings:<section>` (`settings:claude` the Claude page under Providers) or `--open bot:<name>` shows that screen (`bot-advanced:<name>` with its advanced settings unfolded), `--open chats`
//! the menu of the open bot's chats (`chats:icon` and `chats:snooze` with that part open), `--open log` the open chat's action log, `--open exchanges` its lines of messages between two bots opened, `--open side:<title>` that chat beside the one on screen, `--open models` (or `models:<provider>`) the model menu, `--open plan` the plan's usage under its button, `models:effort` with
//! its effort's choices open. `--servers <file>` gives the list of servers (a headless run has none without it);
//! `--open group-new`, `group-edit` and `group-members` show the page that makes a group chat, the one that changes
//! who is in the open one, and its members beside it; `--open computer` the open bot's computer filling the window;
//! `--open server:<name>` (or `server:here`) moves to that server and `--open server-add:<link>` adds one;
//! `--setup` decides the server's setup as for a person (`setup`), and `--setup ai`, `model` or `bots` shows it on that step;
//! `--open connection-add:gmail`, `connection-add:<address>`, `key-add`, `login-add`, `contact-add` and `card-add` open those forms, `login-import:<file>` the vault's import with that file read, `import:<backup>`
//! the Leaf Bot import with that backup chosen, `link:<address>` opens a link as one from outside the app; `--open tool:meetings`,
//! `meeting:<title>` and `meeting-new` show the meetings page, one meeting and the form for a new one; `--table <name>`
//! with `--open bot:<name>` opens that table of the bot (`--table-edit` with its first cell open for writing), `--open tool:apps`
//! the apps. `--open discover:<part>` shows Keşfet on `connections`, `bots` or `skills`; see
//! `discover::open_for_snapshot` for its pages. `--open routine-new:<bot>` opens a new routine of that bot, and
//! `routine-list:<name>`, `routine-settings:<name>`, `routine-versions:<name>` and `routine-step:<name>#<n>` a saved one
//! in its list view, with its settings, with its versions and the newest one's changes, or with one step's window.

// A release build on Windows is a windowed program: started from the Start menu it opens no console beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod chat_media;
mod bot_mail;
mod second_yes;
mod conversation_reviews;
mod browser_profiles;
mod table_copy;
mod outbox;
mod queued_bar;
mod replies_bar;
mod note_history;
mod doctor;
mod person_rules;
mod routine_days;
mod routine_watch_tool;
mod emoji_pick;
mod accent;
mod memory_flags;
mod early_upload;
mod selection_bar;
mod whats_new;
mod app_menu;
mod tray_menu;
mod browser_view;
mod computer;
mod wallpaper;
mod island;
mod screen_ask;
mod screen_native;
mod screen_pick;
mod plan_meter;
mod key_ceremony;
mod keys;
mod general;
mod login_item;
mod home_exit;
mod mac_control;
mod this_mac;
#[cfg(target_os = "macos")]
mod engine;
mod connect;
mod vault_import;
mod vault_keys;
mod vault_contacts;
mod vault_logins;
mod vault_payment;
mod vault_apis;
mod vault_seal;
mod vault_managers;
mod leafbot_import;
mod ask_keys;
mod assistant_import;
mod link_preview;
mod links;
mod next_message;
mod updates;
mod notices;
mod accounts;
mod actions;
mod arriving;
mod apps;
mod board;
mod botpage;
mod bot_form;
mod instructions_doc;
mod cards;
mod show_cards;
mod show_items;
mod file_preview;
mod chat_marks;
mod chat_menu;
mod chat_notes;
mod side_chat;
mod discover;
mod discover_apps;
mod discover_accounts;
mod discover_bots;
mod discover_skills;
mod logos;
mod library;
mod library_folders;
mod mascots;
mod new_bot;
mod doing;
mod find;
mod group;
mod meetings;
mod motion;
mod models;
mod panels;
mod places;
mod settings;
mod setup;
mod mail_settings;
mod memory_settings;
mod person_invite;
mod profile_page;
mod ai_services;
mod defaults;
mod read_aloud;
mod voice;
mod tables;
mod palette;
mod focus;
mod prefs;
mod text;
mod routine;
mod routine_findings;
mod routine_flow;
mod routine_canvas;
mod routine_checks;
mod routine_hook_apps;
mod routine_settings;
mod routine_step_more;
mod routine_steps;
mod routine_templates;
mod routine_trial;
mod routine_trial_options;
mod routine_version_diff;
mod routine_weeks;
mod routine_triggers;
mod servers;
mod openrustbot;
mod openrustbot_here;
mod tunnel;
mod shell;
mod skills;
mod spaces;
mod space_pick;
mod subscriptions;
mod slash;
mod system_open;
mod today;
mod tool_rows;
mod ui;
mod chatapps;
mod telegram;
mod whatsapp;
mod whatsapp_chats;
mod usage;
mod os_notice;
mod web_pane;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use std::time::Duration;

use client::{Api, ChatStore, Endpoint, Update};
use opencode_kit::model::{Assistant, Attachment, Message, Notice, NoticeKind, Part, Transcript, set_user_created};
use protocol::{Author, MessageStatus, ServerMsg};
use rune::{App, AppSpec, Cx, El, Key, KeyEvent, Mods, TextEdit, Tx, Waker, col, el, row};
use rune_knobs::Knobs;
use session_view::composer::{ComposerHost, dock as composer_dock};
use session_view::dock::{Dock, DockHost};
use session_view::palette::{Pal, pal};
use session_view::{TimelineHost, ViewState};
use crate::text::{plural, t};

/// What the network thread passes to the window.
enum Incoming {
    State(protocol::ServerState),
    /// The lists read again after the feed caught up, for the changes it passed over meanwhile.
    Catalog(protocol::ServerState),
    Update(Update),
    /// A line shown in the chat: why a command failed, or what a link the person asked about leads to.
    Failed(String),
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
struct AfterEvents {
    tray: bool,
    models: bool,
    today: bool,
    apps: bool,
    /// The routines whose run moved on, each once.
    routines: Vec<String>,
}

/// What one drain of the inbox changed, which decides whether its commit animates.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drained {
    Nothing,
    /// Only a running turn's news: its text, thoughts and tool calls grow on their springs.
    Stream,
    /// Anything else (a snapshot, a catch-up, a chat or bot changed) lands at once.
    Other,
}

/// The largest file the server takes (`server::files::MAX_BYTES`).
const MAX_FILE: u64 = 25 << 20;

type Inbox = Arc<Mutex<VecDeque<Incoming>>>;

struct Host {
    /// The servers this app can open, and which one the window is on.
    servers: servers::Servers,
    open: servers::Open,
    /// A server to move to once the window is up: one through openrustbot.com, which has no address before its tunnel.
    then_open: Option<servers::Open>,
    /// Another server is being checked or started; the lists wait for it.
    switching: bool,
    /// The window is opening: its opening screen covers it until the server it stays on has answered and sent all
    /// it has saved.
    arriving: bool,
    /// While the window opens, the `rev` its first catch-up reaches: what the server had saved when it said hello.
    catch_up_to: Option<u64>,
    /// The first catch-up has landed, so the chats show all their messages and cards, not some of them.
    caught_up: bool,
    /// The open server the person removed: the window first moves to this computer's server, then it is forgotten.
    forget_on_leave: Option<String>,
    knobs: Knobs,
    clock: f64,
    /// Whether this window is the one in front. Bots' faces move only then: behind another app they rest, and the
    /// window draws nothing while nothing else changes.
    window_focused: bool,
    /// What bots are doing while their turns run, and which have just answered.
    doings: doing::Doings,
    now_ms: i64,
    endpoint: Endpoint,
    /// The data folder in local mode, where a server started again names the port it took.
    local_data: Option<std::path::PathBuf>,
    api: Api,
    runtime: Option<tokio::runtime::Runtime>,
    inbox: Inbox,
    waker: Option<Waker>,
    store: ChatStore,
    chat: Option<String>,
    /// Until the person opens a chat, the window shows the one talked in last. Messages come after the lists,
    /// so that choice is made again once the first catch-up has reached this `rev` (from `hello`).
    first_catch_up: Option<u64>,
    chat_chosen: bool,
    /// The chat a link that started the app named, opened once the chats have come.
    link_waiting: Option<String>,
    /// Whether a newer OpenRustBot is out, and where its download is.
    updates: updates::Updates,
    me: Option<protocol::Person>,
    connected: bool,
    /// Problems to show under every chat (a lost connection, a server that would not start).
    notes: Vec<String>,
    /// Problems to show under one chat (a message that did not go, a command that failed there).
    chat_notes: chat_notes::ChatNotes,
    /// The lost-connection note among `notes`, kept as it was written: it is found by this, not by its words, which
    /// are another language's once the person picks one while the connection is down.
    disconnected: Option<String>,
    talk: Transcript,
    /// The chat as Find reads it: without the lines drawn as cards, whose ids and sizes no one sees.
    findable: Transcript,
    /// The first bot message that came after the person last read the chat open on screen, as it was when they
    /// opened it: the line over it stays while they read on, and replies written meanwhile come under it.
    first_new: Option<(String, String)>,
    /// The chat on screen when last looked, so coming back to it from a page counts as coming onto it.
    entered: Option<String>,
    /// When the person scrolled up from the end of the chat on screen, so the jump button counts the replies since.
    away: Option<(String, i64)>,
    /// Find in the open chat (⌘F).
    find: opencode_feature_find::Find,
    /// Bumped whenever the transcript is rebuilt, so footers redraw.
    version: u64,
    edit: TextEdit,
    /// The suggested next message and its chat, and the bot's reply it was last asked after (`next_message`).
    next: Option<(String, String)>,
    next_asked: Option<String>,
    dock: Dock,
    view: ViewState,
    /// Choices kept on this computer: chat width, send key, sidebar density, zoom.
    prefs: prefs::Prefs,
    /// The person's own picture behind the window, if they chose one.
    wallpaper: wallpaper::Wallpaper,
    /// The people on this computer whose list shows the team's side, by their id on the server.
    team_side: Vec<String>,
    dark: bool,
    /// The look follows the computer's light or dark setting, over `dark`.
    follow_system: bool,
    /// Files from another app are being dragged over the chat.
    drop_over: bool,
    /// Options picked on a waiting card that takes more than one press, by card, until it is sent.
    card_picks: std::collections::HashMap<String, Vec<protocol::CardValue>>,
    /// The question of a waiting card whose own answer is being written in the card, as `(card, question)`, and
    /// the words so far.
    card_writing: Option<(String, String)>,
    card_draft: TextEdit,
    /// What is written in a waiting form's fields, by `card/field`, until it is sent.
    form_edits: std::collections::HashMap<String, TextEdit>,
    /// The form list open, by `card/field`.
    form_open: Option<String>,
    /// Files to go with the next message.
    files: Vec<Attachment>,
    /// What was written, and the files put with it, in chats left before sending, by chat: each comes back when its
    /// chat is opened again.
    drafts: std::collections::HashMap<String, (String, Vec<Attachment>)>,
    /// The ⌘K chat finder: open or not, what is typed in it and the highlighted row.
    finder_open: bool,
    finder: TextEdit,
    picked: usize,
    /// The server's answer to a search of the messages: what was looked for and what it found.
    message_hits: (String, Vec<protocol::MessageHit>),
    /// The server could not search the messages for `message_hits`' words.
    message_hits_failed: bool,
    /// `--finder`: press ⌘K once connected (headless checks).
    press_finder: bool,
    /// `--finder-text <words>`: what is written in it once open, and the capture waits for the messages found.
    finder_text_once: Option<String>,
    screen: panels::Screen,
    bot_panel: panels::BotPanel,
    /// The box making a bot from a name and a face, while it is open.
    new_bot_box: Option<panels::BotPanel>,
    settings: panels::Settings,
    /// The setup this server is given once (`setup`).
    setup: setup::Setup,
    /// The state read to see that a server answers before the window moves to it, so `setup` does not ask again.
    first_state: Option<Box<protocol::ServerState>>,
    /// Recording in the composer, and the speech-to-text model.
    voice: voice::Voice,
    /// The line a panel shows at its top: what was done, or why not.
    said: Option<String>,
    /// Words to put in the text box of the bot's chat that opens next, by bot (`ask_bot`).
    ask_draft: Option<(String, String)>,
    /// The bots' computers: the screen this window shows, and whether it fills the window.
    desk: computer::Desk,
    /// The links that bring the computers' security-key requests, and the requests waiting for the person.
    keys: keys::Keys,
    exit: home_exit::Exit,
    this_mac: this_mac::ThisMac,
    #[cfg(target_os = "macos")]
    engine: engine::Engine,
    /// Everyone on the server, for sharing.
    people: Vec<protocol::PersonInfo>,
    /// `--send`: a message to send once connected (headless checks).
    send_once: Option<String>,
    sent_nonce: Option<String>,
    /// The bot's panel on the right: shown or not.
    panel_open: bool,
    /// The menu of the open bot's chats under the header, and the part of it opened in place.
    chats_menu: bool,
    chat_menu_sub: Option<chat_menu::Sub>,
    /// The chat a chat between two bots was opened from, to go back to.
    between_back: Option<String>,
    /// The lines of messages between two bots opened in place to show them, by the line's message.
    exchanges_open: Vec<String>,
    /// The bot whose open chat was its last of the person's own and was deleted: the server makes it a fresh one,
    /// which opens when it comes.
    main_coming: Option<String>,
    /// The chat whose action log is shown.
    action_log: Option<String>,
    /// A second chat open beside the one on screen, and how wide the window was last drawn, in points.
    side: Option<side_chat::Side>,
    window_w: std::cell::Cell<f32>,
    /// A text box to give the keyboard to on the next frame, once it is drawn.
    focus_soon: Option<String>,
    /// A file a bot sent, looked at in the chat's place.
    preview: Option<file_preview::Preview>,
    /// The pictures and videos the chats show (`chat_media`).
    media: chat_media::ChatMedia,
    /// The model menu under the header's model button, what is searched in it, and the lists it read (`None`
    /// while one is read), by `claude` or provider.
    model_menu: Option<models::ModelMenu>,
    /// The plan's windows under the header's plan button, while it is pressed.
    plan_menu: bool,
    model_query: TextEdit,
    model_lists: std::collections::HashMap<String, Option<protocol::ModelList>>,
    /// The menu over the person at the foot of the list: profile and settings.
    account_menu: bool,
    /// Takes the typing meant for a text box that closed before the typing reached it, which is then dropped: a box
    /// can close and a key come in before the window is drawn again.
    stray_edit: TextEdit,
    /// When each chat was last looked at, so a bot's newer words show as unread.
    seen: std::collections::HashMap<String, i64>,
    /// Words written before the app started are not new to whoever opens it.
    started_ms: i64,
    /// The open bot's library, for its panel.
    shelf: library::Shelf,
    /// The bot whose panel was last filled.
    panel_asked: Option<String>,
    /// The menu a right press on the list opened.
    menu: Option<ui::OpenMenu>,
    /// Where a dragged bot would land, for the line drawn there; and whether one is being dragged.
    drop_at: Option<places::DropAt>,
    dragging: Option<String>,
    /// The day as the Bugün page last read it.
    today: Option<protocol::Today>,
    discover: discover::Discover,
    board: board::Board,
    meetings: meetings::Meetings,
    apps: apps::Apps,
    /// The box asking for a name or a yes.
    asking: Option<ui::Ask>,
    /// The box that puts bots in a team space.
    space_pick: Option<space_pick::Pick>,
    /// The note at the bottom of the window, with its undo.
    toast: Option<ui::Note>,
    marked_unread: ui::Marked,
    /// The field over the list that narrows it to names, while open.
    bot_search: Option<TextEdit>,
    only_unread: bool,
    routine_page: routine::RoutinePage,
    /// The room a routine's canvas has on screen, width and height, as the last frame laid it out.
    flow_room: std::cell::Cell<(f32, f32)>,
    /// ⌘/: the list of keys.
    shortcuts_open: bool,
    /// The chats opened last, the latest first, for ⌘K before anything is written.
    recent_chats: Vec<String>,
    /// Messages on their way, and those that did not go (`outbox`).
    outbox: Vec<outbox::Unsent>,
    /// Attached files on their way to the server, or there (`early_upload`).
    uploads: std::collections::HashMap<u64, early_upload::Up>,
    /// Text of the chat selected, for the bar over the composer (`selection_bar`).
    selected: Option<String>,
    /// The page that makes a group chat or changes who is in one.
    group: group::Form,
    /// The `/` menu's highlighted line, and whether Escape closed it until the text changes.
    slash_pick: usize,
    slash_closed: bool,
    /// The open bot's skills, for its panel.
    panel_skills: Option<(String, Vec<protocol::Skill>)>,
    skills_open: bool,
    skill_form: Option<skills::SkillForm>,
    /// The skills bots proposed to the person, and the one being changed before it is accepted.
    suggestions: Vec<protocol::SkillSuggestion>,
    suggestion_form: Option<skills::SuggestionForm>,
    /// Which count of "proposals changed" events the list above was read at; none before the first read.
    suggestions_version: Option<u64>,
    /// Which count of "connections changed" events the connection list was last brought up to.
    connections_version: u64,
    /// Which count of "profile changed" events the profile here was last brought up to.
    profile_version: u64,
    /// The panel's "Yer" list, while open.
    place_open: bool,
    /// What the buttons under messages show between presses.
    actions: actions::Actions,
}

impl Host {
    fn from_args() -> Self {
        // The language first: the notes below are written in it.
        text::choose(arg("--locale").as_deref().or(prefs::Prefs::load().language));
        let mut notes = vec![];
        if let Some(why) = updates::failed_at_quit() {
            notes.push(t!("updates_install_failed", why = why));
        }
        let servers = servers::Servers::load();
        // A server given at start wins over the one remembered; the list still offers the others.
        let remembered = std::env::var_os("OPENRUSTBOT_URL").is_none().then(|| servers.opened()).flatten();
        // A server through openrustbot.com has no address until its tunnel is up: the window opens on this computer's
        // server and moves once the tunnel answers.
        let (remembered, then_open) = match remembered {
            Some(r) if r.relayed().is_some() => (None, Some(servers::Open::Remote(r.id.clone()))),
            other => (other, None),
        };
        let open = match (std::env::var_os("OPENRUSTBOT_URL"), remembered) {
            (Some(_), _) => servers::Open::Given,
            (None, Some(remote)) => servers::Open::Remote(remote.id.clone()),
            (None, None) => servers::Open::Here,
        };
        let local_data = (open == servers::Open::Here).then(local_data_dir);
        let endpoint = match (std::env::var("OPENRUSTBOT_URL"), remembered) {
            (Err(_), Some(remote)) => Endpoint { base: remote.base.clone(), key: remote.key.clone() },
            (Ok(base), _) => {
                let key = std::env::var("OPENRUSTBOT_ACCESS_KEY").ok().or_else(|| {
                    let dir = std::env::var("OPENRUSTBOT_DATA_DIR").unwrap_or_else(|_| "data".into());
                    std::fs::read_to_string(std::path::Path::new(&dir).join("access-key")).ok().map(|k| k.trim().to_owned())
                });
                if key.is_none() {
                    notes.push(t!("main_no_access_key").into());
                }
                Endpoint { base: base.trim_end_matches('/').to_owned(), key: key.unwrap_or_default() }
            }
            (Err(_), None) => local_server(&local_data_dir(), &mut notes),
        };
        let mut host = Self::with(endpoint, local_data, notes, servers, open);
        host.then_open = then_open;
        host.arriving = true;
        host.press_finder = std::env::args().any(|a| a == "--finder");
        host.finder_text_once = arg("--finder-text");
        host.send_once = arg("--send");
        host
    }

    /// A window on `endpoint` with nothing read from it yet. `from_args` makes the first one; opening another
    /// server makes a new one, so nothing of the last server's people, bots or chats stays behind.
    fn with(endpoint: Endpoint, local_data: Option<PathBuf>, notes: Vec<String>, servers: servers::Servers, open: servers::Open) -> Self {
        setup::note_start();
        let prefs = prefs::Prefs::load();
        // The language now shown: `from_args` chose it, and a pick in Settings since then stays when another server is
        // opened, as a `--locale` given at start would not let it.
        let locale = text::current().id();
        Host {
            servers,
            open,
            then_open: None,
            switching: false,
            arriving: false,
            catch_up_to: None,
            caught_up: false,
            forget_on_leave: None,
            knobs: Knobs::default(),
            clock: 0.0,
            window_focused: true,
            doings: doing::Doings::default(),
            now_ms: now_ms(),
            api: Api::new(endpoint.clone()).with_language(&locale),
            endpoint,
            local_data,
            runtime: None,
            inbox: Arc::default(),
            waker: None,
            store: ChatStore::default(),
            chat: None,
            first_catch_up: None,
            chat_chosen: false,
            link_waiting: None,
            updates: Default::default(),
            me: None,
            connected: false,
            notes,
            chat_notes: Default::default(),
            disconnected: None,
            talk: Transcript { session: String::new(), messages: Vec::new() },
            findable: Transcript { session: String::new(), messages: Vec::new() },
            first_new: None,
            entered: None,
            away: None,
            find: Default::default(),
            version: 0,
            edit: TextEdit::new(""),
            next: None,
            next_asked: None,
            dock: Dock::default(),
            view: ViewState::default(),
            prefs,
            wallpaper: wallpaper::Wallpaper::load(),
            team_side: spaces::load_team_side(),
            dark: match arg("--theme") {
                Some(theme) => theme != "light",
                None => settings::saved_theme() != Some("light".into()),
            },
            drop_over: false,
            card_picks: Default::default(),
            card_writing: None,
            card_draft: TextEdit::new(""),
            form_edits: Default::default(),
            form_open: None,
            follow_system: arg("--theme").is_none() && settings::saved_theme().as_deref() == Some("system"),
            files: Vec::new(),
            drafts: Default::default(),
            ask_draft: None,
            finder_open: false,
            finder: TextEdit::new(""),
            picked: 0,
            message_hits: (String::new(), Vec::new()),
            message_hits_failed: false,
            press_finder: false,
            finder_text_once: None,
            screen: panels::Screen::Chat,
            bot_panel: Default::default(),
            new_bot_box: None,
            settings: Default::default(),
            setup: Default::default(),
            first_state: None,
            voice: Default::default(),
            said: None,
            desk: computer::Desk::default(),
            keys: keys::Keys::default(),
            exit: home_exit::Exit::default(),
            this_mac: this_mac::ThisMac::default(),
            #[cfg(target_os = "macos")]
            engine: engine::Engine::default(),
            people: Vec::new(),
            send_once: None,
            sent_nonce: None,
            panel_open: true,
            chats_menu: false,
            chat_menu_sub: None,
            between_back: None,
            exchanges_open: Vec::new(),
            main_coming: None,
            action_log: None,
            side: None,
            window_w: std::cell::Cell::new(0.0),
            focus_soon: None,
            preview: None,
            media: Default::default(),
            model_menu: None,
            plan_menu: false,
            model_query: TextEdit::new(""),
            model_lists: Default::default(),
            account_menu: false,
            stray_edit: TextEdit::new(""),
            seen: Default::default(),
            started_ms: now_ms(),
            shelf: Default::default(),
            panel_asked: None,
            menu: None,
            drop_at: None,
            dragging: None,
            today: None,
            discover: Default::default(),
            board: Default::default(),
            meetings: Default::default(),
            apps: Default::default(),
            asking: None,
            space_pick: None,
            toast: None,
            marked_unread: Default::default(),
            bot_search: None,
            only_unread: false,
            routine_page: Default::default(),
            flow_room: Default::default(),
            shortcuts_open: false,
            recent_chats: Vec::new(),
            outbox: Vec::new(),
            uploads: Default::default(),
            selected: None,
            group: Default::default(),
            slash_pick: 0,
            slash_closed: false,
            panel_skills: None,
            skills_open: false,
            skill_form: None,
            suggestions: Vec::new(),
            suggestion_form: None,
            suggestions_version: None,
            connections_version: 0,
            profile_version: 0,
            place_open: false,
            actions: actions::Actions::default(),
        }
    }

    /// Runs `work` on the network thread; whatever it returns lands in the inbox.
    fn spawn(&self, work: impl std::future::Future<Output = Option<Incoming>> + Send + 'static) {
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return };
        let inbox = self.inbox.clone();
        rt.spawn(async move {
            if let Some(item) = work.await {
                inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(item);
                waker();
            }
        });
    }

    fn send(&mut self, typed: String) {
        let Some(chat) = self.chat.clone() else {
            self.note_here(t!("main_send_offline").into());
            self.rebuild();
            return;
        };
        self.send_in(chat, typed);
    }

    /// Sends `typed` in `chat`. The files waiting in the composer go only with a message in the chat on screen; the
    /// chat beside it has none. The message a reply answers goes with one in its own chat, either of the two.
    pub(crate) fn send_in(&mut self, chat: String, typed: String) {
        let main = self.chat.as_deref() == Some(chat.as_str());
        // Not connected: the message waits over the composer, with its files, to be sent once the app is.
        if self.me.is_none() {
            let files = if main { std::mem::take(&mut self.files) } else { Vec::new() };
            if !typed.is_empty() || !files.is_empty() {
                let reply = actions::take_reply(self, &chat);
                self.outbox.push(outbox::Unsent {
                    chat,
                    nonce: client::nonce(),
                    words: typed,
                    files,
                    reply: reply.map(|r| protocol::Quoted { id: r.message, text: r.text }),
                    error: Some(t!("outbox_waits_for_connection").into()),
                    offline: true,
                });
            }
            self.rebuild();
            return;
        }
        // A waiting card takes its answer first; files stay for the next message, and a secret never goes as one.
        if let Some(card) = self.store.waiting_card(&chat) {
            if is_secret(card) && typed.is_empty() {
                return;
            }
            if let Some(values) = card_answer(card, &typed) {
                let (api, id) = (self.api.clone(), card.id.clone());
                self.spawn(async move { api.answer_card(&id, values).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
                return;
            }
        }
        let files = if main { std::mem::take(&mut self.files) } else { Vec::new() };
        let nonce = client::nonce();
        let reply = actions::take_reply(self, &chat);
        self.sent_nonce = Some(nonce.clone());
        // A new message answers what went wrong in this chat before.
        self.chat_notes.clear(&chat);
        self.send_out(outbox::Unsent {
            chat,
            nonce,
            words: typed,
            files,
            reply: reply.map(|r| protocol::Quoted { id: r.message, text: r.text }),
            error: None,
            offline: false,
        });
        self.rebuild();
    }

    /// Takes `chat`'s timeline to its end and has it follow from there: a message the person just sent stands
    /// below whatever they were reading, so without this it lands out of sight when they had scrolled even a
    /// little way up.
    pub(crate) fn to_latest(&mut self, chat: &str, tx: &mut Tx) {
        self.ends_mut().set_at_end(chat, true);
        tx.scroll_to_bottom_instant(format!("scroll-{chat}"));
    }

    /// The words of a message taken back return to the composer of its chat, to write again.
    /// The chat shown beside the main one, if any.
    pub(crate) fn side_chat(&self) -> Option<&str> {
        self.side.as_ref().map(|x| x.chat.as_str())
    }

    pub(crate) fn rewound(&mut self, chat: &str, words: String) {
        if self.chat.as_deref() == Some(chat) && !words.is_empty() {
            self.edit.replace_text(words);
            self.edit.focused = true;
        } else if let Some(side) = self.side.as_mut().filter(|x| x.chat == chat && !words.is_empty()) {
            side.edit.replace_text(words);
            side.edit.focused = true;
            self.edit.focused = false;
        } else if !words.is_empty() {
            // The person moved to another chat while the message was taken back: the words wait in its draft.
            add_to_draft(&mut self.drafts, chat, &words, "\n\n");
        }
        self.rebuild();
    }

    /// Shows `chat`; a draft and its files belong to the chat they were written in, so they are kept with it and come
    /// back when it is opened again.
    pub(crate) fn select(&mut self, chat: &str) {
        self.recent_chats.retain(|c| c != chat);
        self.recent_chats.insert(0, chat.to_owned());
        self.recent_chats.truncate(palette::RECENT);
        self.follow_chat_side(chat);
        self.chat_chosen = true;
        self.mark_seen();
        // Opening any chat leaves the one between two bots; `open_between` sets it again after this. Nor does a
        // fresh chat on its way take the screen from one the person chose.
        self.between_back = None;
        self.main_coming = None;
        self.screen = panels::Screen::Chat;
        self.close_chats_menu();
        self.model_menu = None;
        self.plan_menu = false;
        self.account_menu = false;
        // A form's list and a file looked at belong to the chat left behind.
        self.form_open = None;
        if self.preview.is_some() {
            self.close_preview();
        }
        if self.chat.as_deref() != Some(chat) {
            // A secret being typed (a password a card asks for) is not kept.
            let written = if self.edit.is_secure() { String::new() } else { self.edit.text.clone() };
            let files = std::mem::take(&mut self.files);
            let left = self.chat.replace(chat.to_owned());
            let (words, files) = swap_draft(&mut self.drafts, left, chat, written, files);
            self.edit = TextEdit::new(&words);
            // A chat opened is one to write in.
            self.edit.focused = true;
            self.files = files;
        }
        if self.ask_draft.as_ref().is_some_and(|(bot, _)| self.open_bot_id() == Some(bot.as_str()))
            && let Some((_, words)) = self.ask_draft.take()
        {
            self.edit = TextEdit::new(&words);
            self.edit.focused = true;
        }
        if !self.track_entry() {
            self.mark_seen();
        }
        self.read_open_bot_models();
        self.ask_panel();
        self.rebuild();
    }

    /// Coming onto a chat, from another one or from a page over it, places the line over its first new message
    /// before the chat counts as read; leaving one counts what was on screen as read. False when nothing changed.
    fn track_entry(&mut self) -> bool {
        let here = if self.screen == panels::Screen::Chat { self.chat.clone() } else { None };
        if here == self.entered {
            return false;
        }
        if let Some(left) = self.entered.take() {
            self.seen_until_now(left);
        }
        if let Some(chat) = here.clone() {
            self.first_new = self.first_unread(&chat).map(|m| (chat.clone(), m));
            self.seen_until_now(chat);
        }
        self.entered = here;
        self.rebuild();
        true
    }

    /// The first bot message after what the person read in `chat`, by the rule the list's unread dot follows; none
    /// when the chat starts with it, as then the whole chat is new.
    fn first_unread(&self, chat: &str) -> Option<String> {
        let since = self.seen.get(chat).copied().unwrap_or(self.started_ms).max(self.started_ms);
        let messages = self.store.messages(chat);
        messages.iter().skip(1).find(|m| matches!(m.author, Author::Bot { .. }) && m.created_at > since).map(|m| m.id.clone())
    }

    /// Opens a new chat with `bot` and shows it once the server made it.
    fn open_chat(&self, bot: String) {
        let api = self.api.clone();
        self.spawn(async move {
            match api.new_chat(&bot, None).await {
                Ok(chat) => Some(Incoming::Opened(chat)),
                Err(e) => Some(Incoming::Failed(t!("main_chat_open_failed", why = format!("{e:#}")))),
            }
        });
    }

    /// Reads files to go with the next message; a folder or a file over the server's limit is named in a note.
    fn attach(&mut self, paths: &[PathBuf]) {
        use session_view::composer::attachments::{mime_for, name_of, push_unique};
        for path in paths {
            let name = name_of(path);
            let read = std::fs::metadata(path).map_err(|e| e.to_string()).and_then(|m| {
                if m.is_dir() {
                    Err(t!("main_attach_dir").to_owned())
                } else if m.len() > MAX_FILE {
                    Err(t!("main_attach_big", mb = MAX_FILE >> 20))
                } else {
                    std::fs::read(path).map_err(|e| e.to_string())
                }
            });
            match read {
                Ok(bytes) => {
                    let mime = mime_for(path, bytes.get(..4096).unwrap_or(&bytes));
                    let file = Attachment { mime: mime.into(), name, bytes: bytes.into(), media: None };
                    if push_unique(&mut self.files, file.clone()) {
                        self.upload_early(&file);
                    }
                }
                Err(e) => self.note_here(t!("main_attach_failed", name = name, why = e)),
            }
        }
        self.rebuild();
    }

    /// The chats the finder shows for what is typed in it, at most a screenful: the chat's id and its line.
    /// Masks the composer while the chat waits on a secret. The field starts empty either way: a draft written
    /// before is not sent as the secret, and a secret not sent is not shown once the card closes.
    fn sync_secret(&mut self) {
        let secret = self.chat.as_deref().and_then(|c| self.store.waiting_card(c)).is_some_and(is_secret);
        if self.edit.is_secure() == secret {
            return;
        }
        let focused = self.edit.focused;
        self.edit = TextEdit::new("");
        self.edit.focused = focused;
        self.edit.set_secure(secret);
    }

    /// Stops the turn of a thread's chat, which ends the thread as stopped; its bot is not woken for it.
    pub(crate) fn stop_thread(&self, chat: String) {
        let api = self.api.clone();
        self.spawn(async move { api.stop(&chat).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
    }

    fn command(&self, what: &'static str) {
        let Some(chat) = self.chat.clone() else { return };
        let api = self.api.clone();
        self.spawn(async move {
            let result = match what {
                "stop" => api.stop(&chat).await,
                _ => api.continue_turn(&chat).await,
            };
            result.err().map(|e| Incoming::Failed(format!("{e:#}")))
        });
    }

    /// What a batch of events asked to be read or shown again, done once for all of them.
    fn after_events(&mut self, after: AfterEvents) {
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
            self.ask_today();
        }
        if after.apps {
            self.ask_apps_quietly();
        }
    }

    /// Applies what the network thread delivered, and says how the change should land.
    fn drain(&mut self) -> Drained {
        let items: Vec<Incoming> = self.inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain(..).collect();
        if items.is_empty() {
            return Drained::Nothing;
        }
        let stream = items.iter().all(|item| {
            matches!(
                item,
                Incoming::Update(Update::Event(
                    ServerMsg::TurnStarted { .. } | ServerMsg::Delta { .. } | ServerMsg::Thought { .. } | ServerMsg::Tool { .. }
                ))
            ) || matches!(item, Incoming::Update(Update::Event(ServerMsg::Message { message, .. })) if matches!(message.author, Author::Bot { .. }))
        });
        // What the events below ask of the tray, the day page, the apps and the models is done once for the batch,
        // after it: a catch-up or a busy stretch brings hundreds of events, each of which asked again before.
        let mut after = AfterEvents::default();
        for item in items {
            match item {
                Incoming::Catalog(state) => self.catalog_read_again(state),
                Incoming::State(state) => {
                    // Back on the server: what could not be fetched before is asked for again.
                    self.media.forget_missing();
                    self.store.set_catalog(state.bots, state.groups, state.chats);
                    self.store.set_routines(state.routines);
                    self.load_routines_health();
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
                    self.me = Some(state.me);
                    self.send_written_offline();
                    // The chat shown on arriving is not opened through `select`, so its bot's list is read here.
                    self.read_open_bot_models();
                    self.check_setup();
                    self.arrived();
                    // This computer's server goes on the account the app is signed in to, once it answers.
                    self.openrustbot_link_here();
                    self.load_push();
                    match arg("--open").as_deref() {
                        Some("settings") => self.open_settings(),
                        Some("settings:claude") => {
                            self.open_settings();
                            self.open_tab(panels::Tab::Providers);
                            self.manage_claude();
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
                        Some("pair") => {
                            self.open_settings();
                            self.settings.tab = panels::Tab::Connection;
                            self.pair();
                        }
                        Some(bot) if bot.starts_with("bot:") || bot.starts_with("bot-advanced:") => {
                            let (kind, name) = bot.split_once(':').unwrap_or((bot, ""));
                            let id = self.store.bots().iter().find(|b| b.name == name).map(|b| b.id.clone());
                            if let Some(id) = id {
                                self.open_bot(&id);
                                self.bot_panel.advanced = kind == "bot-advanced";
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
                // What came with it in this batch is the last server's and goes with it.
                Incoming::Switch { endpoint, open, local_data, state } => {
                    self.switch_to(endpoint, open, local_data, state);
                    return Drained::Other;
                }
                Incoming::Opened(chat) => {
                    let id = chat.id.clone();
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
                    if let Some(note) = self.disconnected.take() {
                        self.notes.retain(|n| *n != note);
                    }
                }
                Incoming::Update(Update::Moved(endpoint)) => {
                    self.api.set_endpoint(endpoint.clone());
                    self.endpoint = endpoint;
                }
                Incoming::Update(Update::Disconnected(why)) => {
                    if self.connected || self.notes.is_empty() {
                        if let Some(note) = self.disconnected.take() {
                            self.notes.retain(|n| *n != note);
                        }
                        let note = t!("main_disconnected", why = why);
                        self.notes.push(note.clone());
                        self.disconnected = Some(note);
                    }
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
                    }
                    // A message's emoji, a pin, a deletion or a turn starting changes what a message's buttons show.
                    if matches!(
                        event,
                        ServerMsg::Message { .. } | ServerMsg::MessagesDeleted { .. } | ServerMsg::Chat { .. } | ServerMsg::TurnStarted { .. } | ServerMsg::TurnSnapshot { .. } | ServerMsg::Hello { .. }
                    ) {
                        self.actions.version += 1;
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
                Incoming::AnswerFailed(e) => {
                    island::answer_failed();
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
        self.rebuild();
        if stream { Drained::Stream } else { Drained::Other }
    }

    /// The panel shows the open bot's skills and library: asks for them whenever another bot's chat comes up.
    fn ask_panel(&mut self) {
        // The proposals are read again whenever the server says they changed.
        let version = self.store.skill_suggestions_changes();
        if self.suggestions_version != Some(version) {
            self.suggestions_version = Some(version);
            self.load_suggestions();
        }
        // A sign-in finishes in the browser, where the app does not hear it: the server says so, and a list that is
        // shown is read again. One never read is read when its page opens.
        let version = self.store.connections_changes();
        if self.connections_version != version {
            self.connections_version = version;
            if self.settings.connect.list.is_some() {
                self.load_connections();
            }
        }
        // The person changed their name or picture on another device: the account menu and the profile page follow.
        let version = self.store.profile_changes();
        if self.profile_version != version {
            self.profile_version = version;
            self.profile_changed_elsewhere();
        }
        let open = self.open_bot_id().map(str::to_owned);
        if open != self.panel_asked {
            self.panel_skills = None;
            // The box belongs to the bot that was open; the first bot shown after start keeps one opened for it.
            if self.panel_asked.is_some() {
                self.skills_open = false;
                self.skill_form = None;
                self.suggestion_form = None;
            }
            if let Some(bot) = &open {
                self.load_skills(bot.clone());
                if self.prefs.library {
                    self.load_library(bot.clone());
                }
            }
            self.panel_asked = open;
        }
    }

    /// Whatever the open chat shows has been read: stamped up to its latest message, whose time is the server's.
    pub(crate) fn mark_seen(&mut self) {
        if self.screen != panels::Screen::Chat {
            return;
        }
        let Some(chat) = self.chat.clone() else { return };
        self.seen_until_now(chat);
    }

    fn seen_until_now(&mut self, chat: String) {
        self.marked_unread.remove(&chat);
        let last = self.store.messages(&chat).last().map_or(0, |m| m.created_at);
        let at = self.now_ms.max(last);
        let seen = self.seen.entry(chat).or_insert(0);
        *seen = (*seen).max(at);
    }

    fn live(&self) -> bool {
        self.chat.as_deref().is_some_and(|c| self.store.live(c).is_some())
    }

    /// What carrying on the chat's last turn is called, when `turn` is that turn, it ended without finishing and
    /// nothing runs now: Continue after an interruption or a stop, Retry after a failure.
    fn carry_on(&self, turn: &str) -> Option<&'static str> {
        let chat = self.chat.as_deref()?;
        if self.store.live(chat).is_some() {
            return None;
        }
        let last = self.store.messages(chat).last().filter(|m| matches!(m.author, Author::Bot { .. }))?;
        if last.turn.as_deref().unwrap_or(&last.id) != turn {
            return None;
        }
        match last.status {
            MessageStatus::Interrupted | MessageStatus::Stopped => Some(t!("main_continue")),
            MessageStatus::Failed => Some(t!("main_retry")),
            _ => None,
        }
    }

    fn answer_card(&self, card: String, values: Vec<protocol::CardValue>) {
        let api = self.api.clone();
        self.spawn(async move { api.answer_card(&card, values).await.err().map(|e| Incoming::AnswerFailed(format!("{e:#}"))) });
    }

    /// Fetches a file sent in the chat and opens it with the app the computer opens such files with, or saves it
    /// to Downloads and shows it in the Finder.
    fn fetch_file(&self, source: file_preview::Source, name: String, save: bool) {
        let api = self.api.clone();
        self.spawn(async move {
            let run = async {
                let at = file_preview::fetch(&api, &source, &name, save).await?;
                if save {
                    crate::system_open::reveal(&at)?;
                    return anyhow::Ok(None);
                }
                let opened = crate::system_open::open_file(&at)?;
                anyhow::Ok((!opened).then(|| Incoming::Failed(t!("main_file_shown_not_run", name = name))))
            };
            run.await.unwrap_or_else(|e| Some(Incoming::Failed(t!("main_file_open_failed", why = format!("{e:#}")))))
        });
    }

    fn skip_card(&self, card: String) {
        let api = self.api.clone();
        self.spawn(async move { api.skip_card(&card).await.err().map(|e| Incoming::Failed(format!("{e:#}"))) });
    }

    fn rebuild(&mut self) {
        let chat = self.chat.clone().unwrap_or_default();
        let first_new = self.first_new.as_ref().filter(|(c, _)| *c == chat).map(|(_, m)| m.clone());
        let marks = Marks { now: self.now_ms, first_new };
        self.side_check();
        let (all, turns) = (self.prefs.all, &self.actions);
        let notes: Vec<String> = self.notes.iter().chain(self.chat_notes.of(&chat)).cloned().collect();
        self.talk = transcript(&self.store, &chat, &notes, self.me.as_ref().map(|m| m.id.as_str()), Some(&marks), &|turn| all || turns.whole(turn));
        self.findable = find::findable(&self.talk);
        if let Some(side) = &mut self.side {
            side.talk = transcript(&self.store, &side.chat, self.chat_notes.of(&side.chat), self.me.as_ref().map(|m| m.id.as_str()), None, &|turn| all || turns.whole(turn));
        }
        self.version += 1;
        self.sync_secret();
        self.desk_sync();
        self.keys_sync();
        self.exit_sync();
        self.this_mac_sync();
        #[cfg(target_os = "macos")]
        self.engine_sync();
    }

    /// For headless checks: the sent message has its answer, and an open panel has what it reads.
    fn ready(&self) -> bool {
        let Some(chat) = self.chat.as_deref() else { return false };
        if !self.connected || self.switching || self.settings.server_busy {
            return false;
        }
        // The header waits for the open bot's model list, to name its model as the list does.
        if let Some(bot) = self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id))
            && bot.model.as_deref().is_some_and(|m| !m.is_empty())
            && !self.model_lists.get(&models::connection_of(bot)).is_some_and(|l| l.is_some())
        {
            return false;
        }
        // The model menu waits for its providers and the list it shows.
        if let Some(m) = &self.model_menu
            && !(self.settings.providers.is_some() && self.model_lists.get(&m.viewed).is_some_and(|l| l.is_some()))
        {
            return false;
        }
        // The chat waits for the pictures and videos it shows.
        if self.media.fetching() {
            return false;
        }
        // The account menu waits to know whether this computer's server runs.
        if self.account_menu && self.settings.here_running.is_none() {
            return false;
        }
        if !setup::ready(self) {
            return false;
        }
        let pairing = arg("--open").as_deref() == Some("pair");
        let read = match self.screen {
            panels::Screen::Chat => true,
            panels::Screen::Bot(_) => self.bot_panel.notes.is_some() && self.bot_panel.follow_ups.is_some() && self.bot_panel.tables.is_some() && self.bot_panel.table_open.as_ref().is_none_or(|o| o.rows.is_some()),
            panels::Screen::NewBot | panels::Screen::Group(_) => true,
            panels::Screen::Routine => routine::read(self),
            panels::Screen::Tool(_) => today::read(self),
            panels::Screen::Settings => {
                let f = &self.settings;
                let tab = match f.tab {
                    panels::Tab::Connections => f.connect.list.is_some(),
                    panels::Tab::Vault => f.connect.keys.is_some() && f.connect.logins.list.is_some() && f.connect.contacts.list.is_some() && f.connect.payment.list.is_some() && f.connect.apis.list.is_some() && f.connect.managers.list.is_some(),
                    panels::Tab::Notices => f.push.is_some(),
                    panels::Tab::WhatsApp => f.whatsapp.links.is_some() && f.whatsapp.chats.drafts.is_some() && (f.whatsapp.shown().is_none() || f.whatsapp.chats.list.is_some()),
                    panels::Tab::Memory => f.memory.is_some(),
                    panels::Tab::Services => f.memory.is_some() && self.voice.settings.is_some(),
                    // The model choices and the subscriptions are shown to whoever manages the server.
                    panels::Tab::Providers => !self.manages() || (f.subs.list.is_some() && f.server.is_some()),
                    panels::Tab::Connection => f.here_running.is_some(),
                    _ => true,
                };
                f.providers.is_some() && f.notes.is_some() && f.sessions.is_some() && (!pairing || f.pair.is_some()) && tab
            }
        };
        if !read && self.said.is_none() {
            return false;
        }
        // `--finder-text` waits for its words to be written and for the server's answer to them.
        if self.finder_text_once.is_some() || (self.finder_open && self.message_hits.0 != self.finder.text.trim()) {
            return false;
        }
        match &self.sent_nonce {
            None => self.send_once.is_none(),
            Some(nonce) => {
                let msgs = self.store.messages(chat);
                let mine = msgs.iter().position(|m| m.client_nonce.as_deref() == Some(nonce.as_str()));
                mine.and_then(|i| msgs.get(i + 1..)).is_some_and(|after| after.iter().any(|m| matches!(m.author, Author::Bot { .. })))
                    && self.store.live(chat).is_none()
            }
        }
    }
}

/// The store as a `session-view` transcript. A person's message becomes a user message; a bot message and
/// the live turn become an assistant message keyed by the turn, so the streamed turn and its saved message
/// are one row.
///
/// The timeline takes everything between two prompts as one turn, names no bot and reports only the turn's
/// last error. A line between two bot messages ends the first one's steps, so its error shows; such a line
/// starts a bot message that follows another's (a routine's run, a continued turn, another bot), and every bot
/// message in a chat with more than one bot, where it names the bot. Someone else's message starts with
/// their name.
/// What the chat shows between its messages besides them: the day and time over the first message and after an hour's
/// silence, and the line over the first new message.
struct Marks {
    now: i64,
    first_new: Option<String>,
}

/// Over a message an hour or more after the one before it, or the first.
fn needs_day(before: Option<i64>, at: i64) -> bool {
    before.is_none_or(|b| at - b > 3_600_000)
}

fn transcript(store: &ChatStore, chat: &str, notes: &[String], me: Option<&str>, marks: Option<&Marks>, open: &dyn Fn(&str) -> bool) -> Transcript {
    let saved: Vec<&protocol::ChatMessage> = store.messages(chat).iter().chain(store.pending(chat)).collect();
    let row = store.chats().iter().find(|c| c.id == chat);
    // A chat not listed yet names every bot once more than one has spoken in it.
    let mut bots: Vec<&str> = saved.iter().filter_map(|m| match &m.author {
        Author::Bot { id, .. } => Some(id.as_str()),
        _ => None,
    }).collect();
    bots.sort_unstable();
    bots.dedup();
    // A bot's message names its bot where that is not plain from the chat: in a group, between two bots, or another
    // bot's words in this bot's chat. The chat's own bot needs no name over its every answer.
    let named = |bot: &str| match row {
        Some(c) => c.group.is_some() || c.from_bot.is_some() || c.bot != bot,
        None => bots.len() > 1,
    };
    let label = |messages: &mut Vec<Message>, id: &str, bot: &str, name: &str, after: Option<MessageStatus>| {
        let words = if named(bot) {
            chat_marks::who(bot, name)
        } else {
            match after {
                Some(MessageStatus::Interrupted) => t!("main_notice_continued").to_owned(),
                Some(_) => t!("main_notice_new_reply").to_owned(),
                None => return,
            }
        };
        messages.push(Message::Notice(Notice { id: format!("from-{id}"), kind: NoticeKind::Text(words) }));
    };
    let mut messages = Vec::new();
    // The status of the bot message just before, when the last message was a bot's.
    let mut after = None;
    let mut before = None;
    // The routine runs whose line is drawn, so a run's later steps draw no line of their own.
    let mut runs_shown = Vec::new();
    let live_words = store.live(chat).is_some_and(|l| has_words(&l.parts));
    for (at, m) in saved.iter().enumerate() {
        if let Some(marks) = marks {
            if needs_day(before, m.created_at) {
                let words = format!("{}day:{}", session_view::HOST_PART, shell::day_label(m.created_at, marks.now));
                messages.push(Message::Notice(Notice { id: format!("day-{}", m.id), kind: NoticeKind::Text(words) }));
            }
            if marks.first_new.as_deref() == Some(m.id.as_str()) {
                let words = format!("{}new", session_view::HOST_PART);
                messages.push(Message::Notice(Notice { id: "first-new".into(), kind: NoticeKind::Text(words) }));
            }
        }
        before = Some(m.created_at);
        // What happened rather than what was said: a line between the messages, the run's instructions included.
        if m.event.is_some() {
            if let Some(words) = chat_marks::line(chat, m, &mut runs_shown) {
                messages.push(Message::Notice(Notice { id: format!("mark-{}", m.id), kind: NoticeKind::Text(words) }));
            }
            after = None;
            continue;
        }
        match &m.author {
            Author::Bot { id: bot, name } => {
                let (error, completed) = match m.status {
                    MessageStatus::Interrupted => (Some(t!("main_turn_cut").to_owned()), Some(m.created_at)),
                    MessageStatus::Failed => (Some(m.error.clone().unwrap_or_else(|| t!("main_turn_failed").into())), Some(m.created_at)),
                    MessageStatus::Stopped => (Some(t!("main_turn_stopped").to_owned()), Some(m.created_at)),
                    _ => (None, Some(m.created_at)),
                };
                let id = m.turn.clone().unwrap_or_else(|| m.id.clone());
                label(&mut messages, &id, bot, name, after);
                messages.push(Message::Assistant(Assistant {
                    id: id.clone(),
                    created: m.created_at,
                    completed,
                    error,
                    agent: Some(name.clone()),
                    parts: chat_media::with_named(chat, parts(&m.parts, store, Some(m.created_at), open(&id))),
                    ..Default::default()
                }));
                if has_words(&m.parts) && answered_after(saved.get(at + 1..).unwrap_or_default(), live_words) {
                    let words = format!("{}{chat}:{id}", session_view::HOST_FOOTER);
                    messages.push(Message::Notice(Notice { id: format!("reply-{}", m.id), kind: NoticeKind::Text(words) }));
                }
                after = Some(m.status);
            }
            // The server speaking in a group chat, such as that the bots stopped handing over to each other.
            Author::System => {
                messages.push(Message::Notice(Notice { id: format!("system-{}", m.id), kind: NoticeKind::Text(bubble_text(&m.parts)) }));
                after = None;
            }
            author => {
                set_user_created(&m.id, m.created_at);
                let text = match author {
                    Author::Person { id, name } if me.is_some_and(|me| me != id) => format!("{name}:\n{}", bubble_text(&m.parts)),
                    _ => bubble_text(&m.parts),
                };
                messages.push(Message::User { id: m.id.clone(), text });
                after = None;
            }
        }
    }
    if let Some(live) = store.live(chat) {
        let name = store.bots().iter().find(|b| b.id == live.bot).map_or(live.bot.as_str(), |b| b.name.as_str());
        label(&mut messages, &live.turn, &live.bot, name, after);
        messages.push(Message::Assistant(Assistant {
            id: live.turn.clone(),
            created: now_ms(),
            agent: Some(live.bot.clone()),
            parts: parts(&live.parts, store, None, open(&live.turn)),
            ..Default::default()
        }));
    }
    for (i, note) in notes.iter().enumerate() {
        messages.push(Message::Notice(Notice { id: format!("note-{i}"), kind: NoticeKind::Text(note.clone()) }));
    }
    Transcript { session: chat.to_owned(), messages }
}

/// Whether a bot's reply with words comes in `later` (or runs now, `live_words`) before the person writes again: the
/// timeline then draws the turn's footer under that reply, not under the message before `later`.
fn answered_after(later: &[&protocol::ChatMessage], live_words: bool) -> bool {
    for m in later {
        match &m.author {
            _ if m.event.is_some() => {}
            Author::Bot { .. } if has_words(&m.parts) => return true,
            Author::Bot { .. } | Author::System => {}
            _ => return false,
        }
    }
    live_words
}

fn has_words(parts: &[protocol::Part]) -> bool {
    parts.iter().any(|p| matches!(p, protocol::Part::Text { text } if !text.trim().is_empty()))
}

/// `ended` is when the message was saved, for a finished turn; `None` for the turn running now. A turn shows only
/// its answer, its cards and its files unless `open` (see `focus`).
fn parts(parts: &[protocol::Part], store: &ChatStore, ended: Option<i64>, open: bool) -> Vec<Part> {
    let last = parts.len().saturating_sub(1);
    let keep = focus::kept(parts, ended.is_none());
    parts
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p {
            protocol::Part::Text { text } if open || keep.get(i).copied().unwrap_or(false) => Some(Part::Text { text: text.clone() }),
            protocol::Part::Text { .. } => None,
            // The running turn's last thought says it is still thinking, as a status that goes once the next part
            // arrives, with its words when the whole turn is open.
            protocol::Part::Thought { started_at, ended_at: None, text } if ended.is_none() && i == last => {
                let text = if open { text.clone() } else { String::new() };
                Some(Part::Reasoning { text, started: *started_at, completed: None })
            }
            protocol::Part::Thought { text, started_at, ended_at } if open && !text.trim().is_empty() => {
                Some(Part::Reasoning { text: text.clone(), started: *started_at, completed: Some(ended_at.unwrap_or(*started_at)) })
            }
            protocol::Part::Thought { .. } => None,
            // The commands and tools a bot runs are how it works: folded away, and drawn as the timeline draws a
            // tool call once the person opens the turn. A running turn says it is working on the line under it.
            protocol::Part::Tool { id, name, status, title, error } if open => Some(Part::Tool {
                id: id.clone(),
                name: tool_rows::shown(name)?,
                status: match status {
                    protocol::ToolStatus::Running => opencode_kit::model::ToolStatus::Running,
                    protocol::ToolStatus::Failed => opencode_kit::model::ToolStatus::Error,
                    _ => opencode_kit::model::ToolStatus::Completed,
                },
                title: title.clone().unwrap_or_default(),
                input: serde_json::json!({}),
                files: Vec::new(),
                // A failed step's card says why in the tool's words.
                metadata: error.as_deref().map_or_else(|| serde_json::json!({}), opencode_kit::model::tool_error_metadata),
            }),
            protocol::Part::Tool { .. } => None,
            // Until the timeline draws files, a line naming each.
            // Drawn as cards of their own (`cards::part`); their lines are what a copy of the reply takes.
            protocol::Part::File { id, name, size, .. } => Some(Part::Text { text: cards::file_body(id, name, *size) }),
            protocol::Part::Card { id } => store.card(id).map(|c| Part::Text { text: cards::card_body(c, card_lines(c)) }),
            // Shown over the composer while the message is the chat's last (`replies_bar`).
            protocol::Part::Replies { .. } | protocol::Part::Unknown => None,
        })
        .collect()
}

fn card_lines(card: &protocol::Card) -> String {
    use protocol::{CardSpec, CardState, StatusProgress};
    let mut out = vec![];
    let answer = card.answer.clone().unwrap_or_default();
    let given = |id: &str| answer.values.iter().find(|v| v.id == id).map(|v| v.values.clone()).unwrap_or_default();
    match &card.spec {
        CardSpec::Question { questions } => {
            for q in questions {
                out.push(format!("❓ {}", q.question));
                if let Some(d) = &q.detail {
                    out.push(d.clone());
                }
                for (i, o) in q.options.iter().enumerate() {
                    let more = o.description.as_deref().map(|d| format!(" — {d}")).unwrap_or_default();
                    out.push(format!("   {}. {}{more}", i + 1, o.label));
                }
                // A blank line ends the options' list, so what follows is not read as part of the last one.
                out.push(String::new());
                let chosen: Vec<String> = given(&q.id)
                    .iter()
                    .map(|v| q.options.iter().find(|o| &o.id == v).map_or(v.clone(), |o| o.label.clone()))
                    .collect();
                if card.state == CardState::Answered && q.secret {
                    out.push("→ ••••".into());
                } else if !chosen.is_empty() {
                    out.push(format!("→ {}", chosen.join(", ")));
                }
            }
        }
        CardSpec::Form { title, fields, .. } => {
            out.push(format!("📝 {title}"));
            for f in fields {
                let star = if f.required { " *" } else { "" };
                let value = given(&f.id).into_iter().next().or_else(|| f.value.clone()).unwrap_or_default();
                out.push(format!("   {}{star}: {value}", f.label));
            }
        }
        CardSpec::Status { title, text, progress } => {
            let mark = match progress {
                StatusProgress::Done => "✓",
                StatusProgress::Failed => "✗",
                _ => "⏳",
            };
            out.push(format!("{mark} {title}"));
            out.extend(text.clone());
        }
        CardSpec::Page { title, .. } => out.push(format!("▦ {title}")),
        CardSpec::Stats { .. } | CardSpec::Chart { .. } | CardSpec::Timeline { .. } | CardSpec::Items { .. } => {
            out.extend(card.spec.summary().into_iter().flat_map(|w| w.lines().map(str::to_owned).collect::<Vec<_>>()));
        }
        CardSpec::Unknown => out.push(t!("main_card_unknown").into()),
    }
    // A blank line, so the timeline's markdown does not run what follows into the last option.
    out.push(String::new());
    if let Some(t) = &answer.text {
        out.push(format!("→ “{t}”"));
    }
    match card.state {
        CardState::Pending if is_secret(card) => out.push(t!("main_card_secret").into()),
        CardState::Pending if cards::pressable(card) => out.push(t!("main_card_press").into()),
        CardState::Pending => out.push(t!("main_card_type").into()),
        CardState::Skipped => out.push(t!("main_card_skipped").into()),
        CardState::Expired => out.push(t!("main_card_expired").into()),
        _ => {}
    }
    out.join("\n").trim_end().to_owned()
}

/// A card that asks one secret question: what is written goes to the card only.
fn is_secret(card: &protocol::Card) -> bool {
    matches!(&card.spec, protocol::CardSpec::Question { questions } if matches!(questions.as_slice(), [q] if q.secret))
}

/// What is written while a card waits, as the card's own answer when it is one: the secret, or an option of a
/// single question by its letter, number or label. Otherwise the words go as a message, which the server gives the card.
fn card_answer(card: &protocol::Card, typed: &str) -> Option<Vec<protocol::CardValue>> {
    let protocol::CardSpec::Question { questions } = &card.spec else { return None };
    let [q] = questions.as_slice() else { return None };
    let typed = typed.trim();
    if q.secret {
        return Some(vec![protocol::CardValue { id: q.id.clone(), values: vec![typed.into()] }]);
    }
    let lower = typed.to_lowercase();
    let chosen = q.options.iter().enumerate().find(|(i, o)| (i + 1).to_string() == typed || cards::letter(*i).eq_ignore_ascii_case(typed) || o.label.to_lowercase() == lower)?;
    Some(vec![protocol::CardValue { id: q.id.clone(), values: vec![chosen.1.id.clone()] }])
}

/// A person's message as their bubble shows it: its files as lines drawn as cards above it (`cards::file_line`).
fn bubble_text(parts: &[protocol::Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            protocol::Part::Text { text } => Some(text.clone()),
            protocol::Part::File { id, name, size, .. } => Some(cards::file_line(id, name, *size)),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn plain(parts: &[protocol::Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            protocol::Part::Text { text } => Some(text.clone()),
            protocol::Part::File { name, size, .. } => Some(format!("📎 {name} ({})", cards::file_size(*size))),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How many of a reply's tables, and of each table's columns, its menu offers to sort by.
const SORTED_TABLES: usize = 3;
const SORTED_COLUMNS: usize = 8;

impl TimelineHost for Host {
    fn knobs(&self) -> &Knobs {
        &self.knobs
    }
    /// An image's menu, or on a message with a table, copying its tables out as Markdown or as CSV and sorting them; on
    /// one with links, previewing them.
    fn context_menu(&mut self, at: session_view::images::menu::MenuAt, press: rune::PointerPress, tx: &mut Tx) {
        if at.image.is_some() {
            return session_view::images::menu::open_default(self, at, press, tx);
        }
        let (Some(chat), Some(id)) = (at.session.as_deref(), at.message.as_deref()) else { return };
        // A bot's reply is named by its turn.
        let words: Vec<&str> = self
            .store
            .messages(chat)
            .iter()
            .filter(|m| m.id == id || m.turn.as_deref() == Some(id))
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| if let protocol::Part::Text { text } = p { Some(text.as_str()) } else { None })
            .collect();
        let found = table_copy::tables(&words.join("\n\n"));
        let mut links = link_preview::links(&words.join("\n"));
        links.truncate(link_preview::OFFERED);
        if found.is_empty() && links.is_empty() {
            return;
        }
        let markdown = found.iter().map(|t| t.markdown.as_str()).collect::<Vec<_>>().join("\n\n");
        let csv = found.iter().map(|t| table_copy::csv(&t.rows)).collect::<Vec<_>>().join("\n\n");
        let mut menu = rune::PopupMenu::new();
        if !found.is_empty() {
            menu = menu
                .item(rune::PopupItem::new("table-md", plural!("main_copy_table_markdown", found.len())))
                .item(rune::PopupItem::new("table-csv", plural!("main_copy_table_csv", found.len())));
        }
        for (i, link) in links.iter().enumerate() {
            menu = menu.item(rune::PopupItem::new(format!("link-preview-{i}"), t!("link_preview_menu", host = link_preview::host(link))));
        }
        // Each table's columns to sort it by, where it is: its message, its text part and its place in that part.
        let mut sorts: Vec<(String, usize, usize, usize)> = Vec::new();
        let many = found.len() > 1;
        for m in self.store.messages(chat).iter().filter(|m| m.id == id || m.turn.as_deref() == Some(id)) {
            for (part, p) in m.parts.iter().enumerate() {
                let protocol::Part::Text { text } = p else { continue };
                for (at, table) in table_copy::tables(text).iter().enumerate() {
                    let n = sorts.iter().map(|s| (&s.0, s.1, s.2)).collect::<std::collections::BTreeSet<_>>().len() + 1;
                    if n > SORTED_TABLES {
                        continue;
                    }
                    for (column, name) in table.rows.first().into_iter().flatten().enumerate().take(SORTED_COLUMNS) {
                        let name = name.replace("**", "").replace('`', "");
                        let words = if many { t!("main_sort_table_n_by", n = n, column = name) } else { t!("main_sort_table_by", column = name) };
                        menu = menu.item(rune::PopupItem::new(format!("table-sort-{}", sorts.len()), words));
                        sorts.push((m.id.clone(), part, at, column));
                    }
                }
            }
        }
        let chat = chat.to_owned();
        tx.popup_menu(menu, press, move |s: &mut Host, picked, tx| match picked {
            Some("table-md") => tx.copy(markdown.clone()),
            Some("table-csv") => tx.copy(csv.clone()),
            Some(other) if other.starts_with("link-preview-") => {
                if let Some(link) = other.strip_prefix("link-preview-").and_then(|i| i.parse::<usize>().ok()).and_then(|i| links.get(i)) {
                    s.preview_link(link.clone());
                }
            }
            Some(other) => {
                let Some((message, part, at, column)) = other.strip_prefix("table-sort-").and_then(|i| i.parse::<usize>().ok()).and_then(|i| sorts.get(i)) else { return };
                let text = s.store.messages(&chat).iter().find(|m| &m.id == message).and_then(|m| match m.parts.get(*part) {
                    Some(protocol::Part::Text { text }) => Some(text.clone()),
                    _ => None,
                });
                if let Some(sorted) = text.and_then(|t| table_copy::sorted(&t, *at, *column)) {
                    s.store.reword(&chat, message, *part, sorted);
                    s.rebuild();
                }
            }
            _ => {}
        });
    }
    /// A chat's address, from its menu's copied link, opens that chat; a web or mail address opens in the person's
    /// browser or mail program, and says so when it could not. Other links open nothing.
    fn open_link(&mut self, url: &str, _tx: &mut Tx) {
        if let Some(path) = url.strip_prefix(session_view::style::CODE_LINK) {
            self.open_named(path);
        } else if chat_media::looks_like_file(url) {
            // A Markdown link to a file the bot made opens it, as a path in its code does.
            self.open_named(url);
        } else if let Some(chat) = chat_menu::chat_of_link(url) {
            let chat = chat.to_owned();
            self.open_chat_link(&chat);
        } else if system_open::may_open_link(url) {
            self.open_in_browser(url);
        }
    }
    fn rewrite_markdown(src: &str) -> Option<String> {
        chat_media::rewrite_markdown(src)
    }
    /// A path in a reply's code opens the file it names.
    fn code_links(&self, body: &str, live: bool) -> Option<std::rc::Rc<std::collections::HashSet<String>>> {
        chat_media::code_links(body, live)
    }
    fn reply_actions(&self, p: &Pal, session: &str, message: &str) -> Vec<El> {
        actions::reply_buttons(self, p, session, message)
    }
    fn reply_actions_version(&self) -> u64 {
        self.actions.version
    }
    fn reply_raw(&self, message: &str) -> bool {
        self.actions.raw(message)
    }
    // The prompt's buttons stand under it, so its corner holds none.
    fn user_menu(&self, _p: &Pal, _session: &str, _id: &str, _body: &str, _pending: bool) -> Option<El> {
        None
    }
    fn user_actions(&self, p: &Pal, session: &str, id: &str, body: &str) -> Vec<El> {
        actions::own_buttons(self, p, session, id, body)
    }
    fn user_status(&self, p: &Pal, id: &str) -> Option<El> {
        actions::bot_reaction(self, p, id)
    }
    fn user_status_version(&self, id: &str) -> u64 {
        actions::bot_reaction_version(self, id)
    }
    fn reply_badges(&self, p: &Pal, session: &str, message: &str) -> Vec<El> {
        actions::reply_badges(self, p, session, message)
    }
    fn user_quote(&self, p: &Pal, session: &str, id: &str) -> Option<El> {
        actions::user_quote(self, p, session, id)
    }
    fn user_actions_version(&self) -> u64 {
        self.actions.version
    }
    fn clock(&self) -> f64 {
        self.clock
    }
    fn now_ms(&self) -> i64 {
        self.now_ms
    }
    fn active_session_id(&self) -> Option<&str> {
        self.chat.as_deref()
    }
    fn transcript(&self, session: &str) -> Option<&Transcript> {
        if self.talk.session == session {
            return Some(&self.talk);
        }
        self.side.as_ref().map(|x| &x.talk).filter(|t| t.session == session)
    }
    fn with_transcript<R>(&self, session: &str, f: impl FnOnce(&Transcript) -> R) -> Option<R> {
        self.transcript(session).map(f)
    }
    fn transcript_version(&self, _session: &str) -> Option<u64> {
        Some(self.version)
    }
    fn find_row_version(&self, row_key: &str) -> u64 {
        self.find.row_version(row_key)
    }
    fn find_text_highlights(&self, p: &Pal, row_key: &str) -> Vec<rune::TextHighlight> {
        self.find.text_highlights(p, row_key)
    }
    fn find_markdown_highlights(&self, p: &Pal, row_key: &str) -> Vec<(&[std::ops::Range<usize>], rune_kit::Highlight)> {
        self.find.markdown_highlights(p, row_key)
    }
    fn find_row_hits(&self, row_key: &str) -> Option<(&[Vec<std::ops::Range<usize>>], Option<usize>)> {
        self.find.row_hits(row_key)
    }
    fn reduced_motion(&self) -> bool {
        motion::reduced()
    }
    fn timeline_busy(&self, t: &Transcript) -> bool {
        let quiet = matches!(t.messages.iter().rev().find(|m| !matches!(m, Message::Notice(_))), Some(Message::User { id, .. }) if self.actions.answered.contains(id));
        if quiet { self.is_session_live(&t.session) } else { t.busy() }
    }
    fn smooth_timeline(&self) -> bool {
        !self.reduced_motion()
    }
    fn is_session_live(&self, session: &str) -> bool {
        (self.chat.as_deref() == Some(session) && self.live()) || (self.side.as_ref().is_some_and(|x| x.chat == session) && self.store.live(session).is_some())
    }
    /// The step the running turn is at, in place of a bare "working".
    fn working_label_for(&self, session: &str) -> Option<&'static str> {
        self.doings.words(session)
    }
    /// The bot at work leads the line under its turn, working; as the line fades out once the turn has ended, the bot
    /// that ran it stays on it, glad when it answered. Not where its name is over the turn already.
    fn working_lead(&self, _p: &Pal, session: &str) -> Option<El> {
        let live = self.store.live(session);
        let id = match live {
            Some(live) => live.bot.as_str(),
            None => self.store.messages(session).iter().rev().find_map(|m| match &m.author {
                Author::Bot { id, .. } => Some(id.as_str()),
                _ => None,
            })?,
        };
        // Where the turn already has its bot's face and name over it (a group, two bots, another bot's words), a
        // second face on the line under it reads as another bot.
        if self.store.chats().iter().find(|c| c.id == session).is_some_and(|c| c.group.is_some() || c.from_bot.is_some() || c.bot != id) {
            return None;
        }
        let bot = self.store.bots().iter().find(|b| b.id == id)?;
        Some(shell::working_face(self, bot, live.is_some()))
    }
    /// For how long the step has gone on, beside its words.
    fn turn_tail_extra(&self, p: &Pal, session: &str, _lane: bool) -> Option<El> {
        let elapsed = self.doings.elapsed(session)?;
        Some(rune::text(format!("· {elapsed}")).font(session_view::style::UI).color(p.muted))
    }
    /// On the chat's last turn when it ended without finishing: carry it on (the server's Continue), and copy
    /// what went wrong. A waiting card's choices are on the card.
    fn error_actions(&self, p: &Pal, turn: &Assistant) -> Vec<El> {
        use session_view::dock::{Variant, button};
        let Some(label) = self.carry_on(&turn.id) else { return Vec::new() };
        let details = turn.error.clone().unwrap_or_default();
        vec![
            button(p, "resume", label, Variant::Neutral, None, true).on_press_tx(|s: &mut Host, tx: &mut Tx| {
                s.command("continue");
                tx.instant();
            }),
            button(p, "copy-error", t!("main_copy_error"), Variant::GhostMuted, None, true)
                .on_press_tx(move |_: &mut Host, tx: &mut Tx| tx.copy(details.clone())),
        ]
    }
    /// How many bot replies came since the person scrolled up from the end, beside the jump button's arrow.
    fn jump_label(&self, session: &str) -> Option<String> {
        let (chat, since) = self.away.as_ref().filter(|(c, _)| c == session)?;
        let n = self.store.messages(chat).iter().filter(|m| matches!(m.author, Author::Bot { .. }) && m.created_at > *since).count();
        (n > 0).then(|| plural!("main_new_messages", n))
    }
    fn host_part(&self, p: &Pal, body: &str) -> Option<El> {
        shell::divider(p, body).or_else(|| actions::earlier_reply(self, p, body)).or_else(|| chat_marks::part(self, p, body)).or_else(|| cards::part(self, p, body)).or_else(|| chat_media::part(self, p, body))
    }
    /// A card's state, the bot's colour and the store move with the version.
    fn host_part_version(&self) -> u64 {
        self.version
    }
    /// The chat column's width, so the messages and the box under them line up with the header.
    fn content_width(&self) -> f32 {
        // The whole-window choice is as wide as the chat column was laid out, so text, tables and code are
        // measured at the width they show at; the first frame takes the wide width until then.
        self.prefs.column().unwrap_or_else(|| rune::memo::layout_with("chat", |r| r[2]).filter(|w| *w > 0.0).unwrap_or(1180.0))
    }
    /// The person's bubble takes the colour of the bot they write to, a little darker so white words read on it.
    fn bubble_fill(&self, _p: &Pal) -> Option<rune::Color> {
        let bot = self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id))?;
        Some(shell::bot_color(bot).mix(rune::Color::BLACK, 0.18))
    }

    fn timeline_detail(&self) -> session_view::detail::Detail {
        use session_view::detail::{Activity, Category, PRESETS, Placement};
        let mut d = PRESETS.iter().find(|p| p.0 == "compact").map(|p| p.2).unwrap_or_default();
        d.set(Category::Notices, Activity { placement: Placement::Separate, expanded: true });
        d
    }
    session_view::delegate_view_state!(view);
}

impl ComposerHost for Host {
    fn composer_edit(&self) -> &TextEdit {
        &self.edit
    }
    fn composer_edit_mut(&mut self) -> &mut TextEdit {
        &mut self.edit
    }
    fn composer_send(&mut self, tx: &mut Tx) {
        // Send while dictating ends the dictation; its words land in the draft, and Send sends them next.
        if self.voice.dictating() {
            self.voice_finish();
            tx.instant();
            return;
        }
        let typed = self.edit.text.trim().to_owned();
        if typed.is_empty() && self.files.is_empty() {
            return;
        }
        if self.still_uploading() {
            self.note_here(t!("main_attach_wait").into());
            self.rebuild();
            return;
        }
        self.send(typed);
        self.edit = TextEdit::new("");
        self.edit.focused = true;
        self.sync_secret();
        tx.instant();
        if let Some(chat) = self.chat.clone() {
            self.to_latest(&chat, tx);
        }
    }
    fn composer_attachments(&self) -> &[Attachment] {
        &self.files
    }
    fn composer_remove_attachment(&mut self, identity: &str) {
        self.files.retain(|f| session_view::images::identity(f) != identity);
    }
    fn composer_paste_attachment(&mut self, attachment: Attachment) -> bool {
        let added = session_view::composer::attachments::push_unique(&mut self.files, attachment.clone());
        if added {
            self.upload_early(&attachment);
        }
        added
    }
    fn composer_attachment_progress(&self, file: &Attachment) -> Option<u32> {
        self.upload_percent(file)
    }
    fn composer_paste_files(&mut self, files: &[PathBuf]) -> bool {
        self.attach(files);
        true
    }
    fn composer_pick_attachment(&mut self, tx: &mut Tx) {
        tx.open_files(rune::FileDialogOptions::new(), |s: &mut Host, picked: rune::FileDialogFilesResult, tx: &mut Tx| {
            match picked {
                Ok(Some(paths)) => s.attach(&paths),
                Ok(None) => {}
                Err(e) => {
                    s.note_here(t!("main_file_pick_failed", why = e));
                    s.rebuild();
                }
            }
            tx.instant();
        });
    }
    fn composer_has_extra_payload(&self) -> bool {
        !self.files.is_empty()
    }
    fn composer_dictating(&self) -> bool {
        self.voice.dictating()
    }
    fn composer_toolbar_items(&self, p: &Pal, _scope: &str, _queues: bool) -> Vec<El> {
        let mut items = vec![session_view::composer::attach_button::<Self>(p)];
        items.extend(voice::buttons(self, p));
        items.push(rune::spacer().key("room").h(28.0).min_w(0.0));
        items
    }
    fn composer_placeholder(&self) -> String {
        if let Some(next) = self.next_placeholder() {
            next
        } else if self.edit.is_secure() {
            t!("main_message_secret").into()
        } else {
            match self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id)) {
                Some(bot) => t!("main_message_placeholder", bot = bot.name),
                None if group::open(self).is_some() => t!("main_message_group").into(),
                None => t!("main_message_plain").into(),
            }
        }
    }
    fn composer_on_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.slash_key(ev, tx) || self.next_key(ev, tx) || self.send_key(ev, tx) || on_key(self, ev, tx)
    }
    fn composer_on_change(&mut self, _tx: &mut Tx) {
        self.slash_pick = 0;
        self.slash_closed = false;
    }
    fn composer_stop(&mut self, tx: &mut Tx) {
        self.command("stop");
        tx.instant();
    }
    fn composer_face(&self, p: &Pal) -> Option<Vec<El>> {
        session_view::dock::face(self, p)
    }
    fn composer_face_transition(&self) -> rune::Transition {
        session_view::dock::face_transition(&self.knobs)
    }
    fn composer_face_bare(&self) -> bool {
        session_view::dock::bare(self)
    }
}

impl DockHost for Host {
    fn dock(&self) -> &Dock {
        &self.dock
    }
    fn dock_mut(&mut self) -> &mut Dock {
        &mut self.dock
    }
    fn dock_pending(&self, _id: &str) -> Vec<opencode_kit::model::Pending> {
        // Cards come in a later phase.
        Vec::new()
    }
    fn dock_parent(&self, _id: &str) -> Option<String> {
        None
    }
    fn dock_reply_permission(&mut self, _id: &str, _decision: &str) {}
    fn dock_submit_form(&mut self, _id: &str) {}
    fn dock_dismiss_form(&mut self, _id: &str) {}
    fn dock_waiting(&self, _id: &str) -> bool {
        false
    }
}

/// Starts the network thread: the first screen's state, then the live feed.
fn setup(s: &mut Host, waker: Waker) {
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
                    None => client::connect(endpoint, None),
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

/// Starts of a crashed server in a row that came to nothing; after `RESTART_TRIES` the app stops trying, so a
/// server that cannot start is not started again and again.
static FAILED_RESTARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const RESTART_TRIES: u32 = 3;

/// Held while the app looks for, starts or replaces the local server, so the feed and the watch never start two.
static RESTARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How often the watch asks the local server, how long it waits for the answer, and how many unanswered asks in
/// a row (about a minute) make a hang rather than a busy moment.
const WATCH_EVERY: Duration = Duration::from_secs(20);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
const SILENT_ASKS: u32 = 3;

/// Watches the local server: one whose process runs but that has stopped answering is ended and started again.
/// A hung server keeps its connections open, so the feed alone would wait on it for ever.
async fn watch_local_server(data: std::path::PathBuf, (inbox, waker): (Inbox, Waker)) {
    let note = |text: String| {
        inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Failed(text));
        waker();
    };
    let mut silent = 0;
    loop {
        tokio::time::sleep(WATCH_EVERY).await;
        let client::local::Health::Silent(pid) = client::local::health(&data, ANSWER_WITHIN).await else {
            silent = 0;
            continue;
        };
        silent += 1;
        if silent < SILENT_ASKS {
            continue;
        }
        silent = 0;
        let _one_at_a_time = RESTARTING.lock().await;
        // It may have answered again, or been replaced, while the lock was waited for.
        if client::local::health(&data, ANSWER_WITHIN).await != client::local::Health::Silent(pid) {
            continue;
        }
        match client::local::replace(&data, pid, &client::local::server_bin(), &[]).await {
            Ok(local) => {
                *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
                note(t!("main_server_restarted_silent").into());
            }
            Err(e) => note(t!("main_server_restart_failed", why = format!("{e:#}"))),
        }
    }
}

/// Where the local server is after the connection dropped. One that crashed is started again, as opening the
/// app would; one stopped on request stays stopped. A headless check never starts one.
async fn find_local_server(data: &std::path::Path, headless: bool, (inbox, waker): (Inbox, Waker)) -> Option<Endpoint> {
    use client::local::Found;
    use std::sync::atomic::Ordering;
    let note = |text: String| {
        inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Failed(text));
        waker();
    };
    let _one_at_a_time = RESTARTING.lock().await;
    let found = if headless || FAILED_RESTARTS.load(Ordering::Relaxed) >= RESTART_TRIES {
        client::local::joined(data).await.map(Found::Running).unwrap_or(Found::Stopped)
    } else {
        match client::local::find_or_restart(data, &client::local::server_bin(), &[]).await {
            Ok(found) => found,
            Err(e) => {
                let tries = FAILED_RESTARTS.fetch_add(1, Ordering::Relaxed) + 1;
                if tries >= RESTART_TRIES {
                    note(t!("main_server_crashed", tries = tries, why = format!("{e:#}")));
                }
                return None;
            }
        }
    };
    let local = match found {
        Found::Running(local) => local,
        Found::Restarted(local) => {
            FAILED_RESTARTS.store(0, Ordering::Relaxed);
            note(t!("main_server_restarted").into());
            local
        }
        Found::Stopped => return None,
    };
    *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
    Some(local.endpoint)
}

/// The pid of the server the desktop app started in local mode (now or before it was reopened), which an update
/// starts again on its new version; quitting leaves it running. It follows the server the feed finds, so a server
/// started by hand in its place is not stopped, and a pid that ended is never signalled.
static STARTED: Mutex<Option<u32>> = Mutex::new(None);

pub(crate) fn local_data_dir() -> std::path::PathBuf {
    std::env::var_os("OPENRUSTBOT_DATA_DIR").map(std::path::PathBuf::from).unwrap_or_else(client::local::default_data_dir)
}

/// Whether the composer had the focus when the window last lost it.
static COMPOSER_HAD_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Local mode: joins the server on the data folder or starts one. A headless check only joins.
fn local_server(data: &std::path::Path, notes: &mut Vec<String>) -> Endpoint {
    let headless = rune::is_headless();
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            notes.push(t!("main_local_server_failed", dir = data.display(), why = e));
            return Endpoint { base: "http://127.0.0.1:7420".into(), key: String::new() };
        }
    };
    let found = rt.block_on(async {
        if headless {
            client::local::joined(data).await.ok_or_else(|| "no server runs there".to_owned())
        } else {
            client::local::join_or_start(data, &client::local::server_bin(), &[]).await.map_err(|e| {
                if e.is::<client::local::NewerData>() {
                    NEWER_DATA.to_owned()
                } else {
                    format!("{e:#}")
                }
            })
        }
    });
    match found {
        Ok(local) => {
            *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
            local.endpoint
        }
        Err(e) if e == NEWER_DATA => {
            notes.push(t!("main_data_from_newer_version", dir = data.display()));
            Endpoint { base: "http://127.0.0.1:7420".into(), key: String::new() }
        }
        Err(e) => {
            notes.push(t!("main_local_server_failed", dir = data.display(), why = e));
            Endpoint { base: "http://127.0.0.1:7420".into(), key: String::new() }
        }
    }
}

/// Stands for [`client::local::NewerData`] in [`local_server`]'s text errors.
const NEWER_DATA: &str = "\u{0}newer data";

fn tracing_note(msg: &str) {
    eprintln!("openrustbot-desktop: {msg}");
}

impl Host {
    /// Closes whatever box, menu or list is open over the page; false when none was.
    /// Whether a dialog, menu or sheet is open in front of the page.
    fn front_open(&self) -> bool {
        self.asking.is_some()
            || self.space_pick.is_some()
            || self.menu.is_some()
            || self.shortcuts_open
            || self.skills_open
            || self.place_open
            || self.bot_panel.place_open
            || self.bot_panel.share_open.is_some()
            || self.settings.select_open.is_some()
            || self.form_open.is_some()
            || self.routine_page.kind_open
            || self.routine_page.menu.is_some()
            || self.routine_page.editing.is_some()
            || self.routine_page.set.missed_open
            || self.routine_page.set.triggers.any_open()
            || self.routine_page.sheet.is_some()
            || self.routine_page.full
            || self.model_menu.is_some()
            || self.plan_menu
    }

    fn close_front(&mut self) -> bool {
        let open = self.front_open();
        self.asking = None;
        self.space_pick = None;
        self.model_menu = None;
        self.plan_menu = false;
        self.menu = None;
        self.shortcuts_open = false;
        self.skills_open = false;
        self.skill_form = None;
        self.suggestion_form = None;
        self.place_open = false;
        self.bot_panel.place_open = false;
        self.bot_panel.share_open = None;
        self.settings.select_open = None;
        self.form_open = None;
        self.routine_page.menu = None;
        // A menu open over a window closes alone; Escape again closes the window.
        let menu_was_open = std::mem::take(&mut self.routine_page.kind_open) | std::mem::take(&mut self.routine_page.set.missed_open) | self.routine_page.set.triggers.close_menus();
        // A menu open inside a box's window closes first; then the window.
        if let Some(e) = &mut self.routine_page.editing
            && e.open.is_some()
        {
            e.open = None;
        } else if self.routine_page.editing.is_some() && !menu_was_open {
            self.drop_edit();
        } else if self.routine_page.sheet.is_some() && !menu_was_open {
            self.routine_page.sheet = None;
        } else if self.routine_page.full && !menu_was_open {
            // Last, the canvas over the whole window goes back to the page.
            self.routine_page.full = false;
        }
        open
    }
}

/// ⌘K opens and closes the chat finder; Escape closes it.
fn on_key(s: &mut Host, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The bot's computer filling the window takes the keys first: with control they are its keyboard's.
    if computer::on_key(s, ev, tx) {
        return true;
    }
    // The setup takes the whole window: only its own boxes take keys, as the shortcuts would change the screen under it.
    if setup::shown(s) {
        if ev.key == Key::Enter && !ev.mods.cmd && !ev.mods.shift && matches!(s.asking, Some(ui::Ask::Yes { .. })) {
            s.yes_given();
        } else if !(ev.key == Key::Escape && s.close_front()) {
            return false;
        }
        tx.instant();
        return true;
    }
    let digit = match ev.key {
        Key::Command(c) if ev.mods.cmd && !ev.mods.shift => c.to_digit(10).filter(|d| *d >= 1),
        _ => None,
    };
    let beside = match ev.key {
        Key::Command(']' | '}') if ev.mods.cmd && ev.mods.shift => Some(1),
        Key::Command('[' | '{') if ev.mods.cmd && ev.mods.shift => Some(-1),
        _ => None,
    };
    // ⌘F, ⌘G and ⇧⌘G find in the open chat; Escape closes Find first.
    if s.screen == panels::Screen::Chat
        && (opencode_feature_find::shortcut(s, ev, tx) || opencode_feature_find::dismiss_key(s, ev, tx))
    {
        return true;
    }
    // Return answers yes in a box that asks, as its yes button does.
    if ev.key == Key::Enter && !ev.mods.cmd && !ev.mods.shift && matches!(s.asking, Some(ui::Ask::Yes { .. })) {
        s.yes_given();
        tx.instant();
        return true;
    }
    // Escape closes the box or list in front before it leaves the page behind it.
    if ev.key == Key::Escape && s.close_front() {
        tx.instant();
        return true;
    }
    if ev.is_command('k') {
        s.toggle_finder();
    } else if ev.is_command('.') && s.screen == panels::Screen::Chat {
        // Stops the turn the open chat runs, as the stop button does; a chat that runs none is left as it is.
        s.command("stop");
    } else if matches!(ev.key, Key::Command('n' | 'N')) && ev.mods.cmd && ev.mods.shift {
        s.open_new_bot_box(tx);
    } else if ev.is_command('/') {
        s.shortcuts_open = !s.shortcuts_open;
    } else if let Some(d) = digit {
        if !s.open_nth(d as usize - 1) {
            return false;
        }
    } else if let Some(by) = beside {
        if !s.open_beside(by) {
            return false;
        }
    } else if ev.is_command(',') {
        if s.screen == panels::Screen::Settings {
            s.screen = panels::Screen::Chat;
        } else {
            s.open_settings();
        }
    } else if s.finder_open && ev.key == Key::Escape {
        s.finder_open = false;
    } else if s.screen == panels::Screen::Routine && ev.key == Key::Escape {
        s.leave_routine();
    } else if matches!(s.screen, panels::Screen::Bot(_) | panels::Screen::NewBot) && ev.key == Key::Escape {
        s.leave_page();
    } else if matches!(s.screen, panels::Screen::Group(_)) && ev.key == Key::Escape {
        s.leave_group_form();
    } else if s.screen == panels::Screen::Settings && s.settings.accounts.managing && ev.key == Key::Escape {
        // Claude's page sits inside Providers, so Escape goes back to the list before it leaves the settings.
        s.leave_claude();
    } else if s.screen != panels::Screen::Chat && ev.key == Key::Escape {
        s.screen = panels::Screen::Chat;
    } else {
        return false;
    }
    tx.instant();
    true
}

/// The ⌘K finder over the window: typing narrows the chats, the arrows move, Return opens.
fn poll(s: &mut Host, now: f64, tx: &mut Tx) -> bool {
    // After AppKit has finished launching: an icon set before that is replaced by the default one.
    #[cfg(target_os = "macos")]
    {
        static DOCK_ICON: std::sync::Once = std::sync::Once::new();
        DOCK_ICON.call_once(|| {
            if !rune::is_headless() {
                set_dock_icon();
            }
        });
    }
    {
        static WHATS_NEW: std::sync::Once = std::sync::Once::new();
        if !rune::is_headless() {
            WHATS_NEW.call_once(|| s.whats_new_once());
        }
    }
    s.clock = now;
    s.now_ms = now_ms();
    if let Some(key) = s.focus_soon.take() {
        tx.focus(key, false);
    }
    let drained = s.drain();
    let mut changed = drained != Drained::Nothing;
    // A commit no input caused lands at once unless asked to animate, so a running turn's news would jump into
    // place instead of growing; a change that resets what is shown should land at once. Asked first, so any
    // step below that snaps its own change still wins (in one handler the last call does).
    let mut snap = drained == Drained::Other;
    // A reply read aloud to its end turns its button back at once; while one reads, look again shortly.
    if s.actions.poll() {
        changed = true;
        snap = true;
    }
    if s.actions.reading() {
        tx.wake_at(now + 0.5);
    }
    if snap {
        tx.instant();
    } else if drained == Drained::Stream && s.smooth_timeline() {
        tx.animated();
    }
    if let Some(until) = s.toast.as_ref().map(|n| n.until) {
        if s.now_ms >= until {
            s.toast = None;
            changed = true;
        } else {
            tx.wake_at(now + (until - s.now_ms) as f64 / 1000.0);
        }
    }
    if s.press_finder && s.me.is_some() {
        s.press_finder = false;
        tx.send_key(KeyEvent { key: Key::Command('k'), mods: Mods { cmd: true, ..Mods::default() } });
    } else if s.finder_open && let Some(words) = s.finder_text_once.take() {
        s.finder = TextEdit::new(&words);
        s.finder.focused = true;
        s.ask_message_hits();
        changed = true;
    }
    if s.track_entry() {
        changed = true;
        snap = true;
        tx.instant();
    }
    // Scrolled up from the end, the jump button counts from then; back at the end, it counts nothing.
    let far = s.chat.clone().filter(|c| s.screen == panels::Screen::Chat && s.ends().far(c));
    if far.as_ref() != s.away.as_ref().map(|(c, _)| c) {
        s.away = far.map(|c| (c, s.now_ms));
        s.version += 1;
        changed = true;
    }
    changed |= doing::poll(s, now, tx);
    changed |= s.this_mac_poll(now, tx);
    #[cfg(target_os = "macos")]
    {
        changed |= s.engine_poll();
    }
    changed |= s.bot_pointer_tick(now, tx);
    // The strip at the top of the screen learns what waits from the same news, the window open or not.
    if changed {
        island::feed(s);
        screen_ask::feed(s);
    }
    changed |= s.voice_poll(now, tx);
    changed |= s.whatsapp_poll(now, tx);
    let found = s.screen == panels::Screen::Chat && opencode_feature_find::poll(s, tx);
    // `session_view::poll` step by step, to ask for motion right after the timeline paces the text in by a
    // step, which would jump otherwise, and before the steps that may snap their own change (a diagram
    // closing, an image landing).
    let mut polled = session_view::turn_errors::poll(s, tx);
    polled |= session_view::working::sync(s, tx);
    polled |= session_view::disclosure::poll(s, now, tx);
    polled |= session_view::timeline::projection_poll(s, tx);
    let revealed = session_view::line_reveal::poll(s, now, tx);
    if revealed && !snap && s.smooth_timeline() {
        tx.animated();
    }
    polled |= revealed;
    polled |= session_view::copied::poll(s, now, tx);
    polled |= session_view::diagram::poll(s, now, tx);
    polled |= session_view::images::poll(s, now, tx);
    polled |= session_view::poll_math(s);
    changed | found | polled
}

fn view(s: &Host, cx: &mut Cx<Host>) -> El {
    cx.zoom(s.prefs.zoom);
    cx.titlebar_height(shell::TOP_ROW * s.prefs.zoom);
    // The open app's page is a view of its own laid over the window: it shows only while its place is drawn and
    // nothing is drawn over it. The bot's computer over the whole window hides its place on every screen.
    web_pane::set_shown(s.desk.full.is_none() && (apps::page_in_sight(s) || file_preview::in_sight(s)));
    session_view::scroller::set_device_scale(cx.env().scale);
    s.desk.device_scale.set(cx.env().scale);
    shell::register_theme();
    session_view::themes::set_active(&s.prefs.accent.theme());
    let p: &Pal = pal(if s.follow_system { cx.system_dark() } else { s.dark });
    if arriving::shown(s) {
        // Nothing of a server is shown until the one the window stays on has answered.
        let width = cx.window_size().0 / s.prefs.zoom.max(0.5);
        return el().key("root").w_full().h_full().child(arriving::view(p, width)).children(ui::top(s, p));
    }
    let leading = cx.chrome_insets().leading;
    if setup::shown(s) {
        // A server's setup covers the window until it is finished or skipped.
        return el()
            .key("root")
            .w_full()
            .h_full()
            .child(setup::view(s, p))
            .children(models::menu(s, p))
            .children(session_view::overlays(s, p, cx))
            .children(ui::top(s, p));
    }
    // The panel needs room beside the list and a readable chat, and beside a chat open next to it; a narrower window
    // shows it again once widened.
    s.window_w.set(cx.window_size().0 / s.prefs.zoom.max(0.5));
    let beside = if side_chat::shown(s).is_some() { side_chat::SIDE_W } else { 0.0 };
    let wide = cx.window_size().0 >= s.prefs.sidebar + shell::PANEL_W + 520.0 + beside;
    // A panel too narrow to show keeps no screen open for its hidden card.
    s.desk.card_shown.set(false);
    // Always dark, like a screen: the computer's own colours read best on black, and its buttons with them.
    if let Some(full) = computer::full_screen(s, pal(true), (cx.window_size().0 / s.prefs.zoom.max(0.5), cx.window_size().1 / s.prefs.zoom.max(0.5))) {
        // The bot's computer over the whole window, until Collapse or Escape puts it back in its card.
        return el().key("root").w_full().h_full().on_paste(computer::paste).child(full).children(session_view::overlays(s, p, cx)).children(ui::top(s, p));
    }
    if s.screen == panels::Screen::Settings {
        // The settings take the whole window, as a place of their own that Escape or the arrow leaves.
        return el()
            .key("root")
            .w_full()
            .h_full()
            .child(settings::window(s, p, leading))
            .children(palette::view(s, p, cx.window_size().1))
            .children(session_view::overlays(s, p, cx))
            .children(ui::top(s, p));
    }
    if s.screen == panels::Screen::Routine && s.routine_page.full && s.routine_page.view == routine::View::Flow {
        // The flow canvas over the whole window, until its button or Escape puts it back on the page.
        let (w, h) = (cx.window_size().0 / s.prefs.zoom.max(0.5), cx.window_size().1 / s.prefs.zoom.max(0.5));
        s.flow_room.set((w, h));
        return el()
            .key("root")
            .w_full()
            .h_full()
            .child(routine::view(s, p, w, leading))
            .children(palette::view(s, p, cx.window_size().1))
            .children(session_view::overlays(s, p, cx))
            .children(ui::top(s, p));
    }
    let stage = match &s.screen {
        panels::Screen::Bot(_) | panels::Screen::NewBot => botpage::view(s, p),
        panels::Screen::Group(_) => group::view(s, p),
        panels::Screen::Settings => el(),
        panels::Screen::Routine => {
            let (w, h) = (cx.window_size().0 / s.prefs.zoom.max(0.5) - s.prefs.sidebar - 2.0, cx.window_size().1 / s.prefs.zoom.max(0.5));
            s.flow_room.set((w, h));
            routine::view(s, p, w, 0.0)
        }
        panels::Screen::Tool(tool) => today::view(s, p, *tool),
        panels::Screen::Chat => {
            // The chat beside lays out first, at its own width; the chat's own timeline then sets the one the
            // rest of the window is built at.
            let side = side_chat::pane(s, p);
            let chat = s.chat.clone().unwrap_or_default();
            // A chat with nothing said yet shows whom it is with instead of an empty timeline.
            let body = shell::empty_chat(s, p, &chat).unwrap_or_else(|| {
                s.with_transcript(&chat, |t| session_view::timeline_area(s, p, &chat, Some(t), Vec::new(), None))
                    .unwrap_or_else(|| session_view::timeline_area(s, p, &chat, None, Vec::new(), None))
            })
            .on_selection_change(selection_bar::follow);
            let column = col()
                .key("chat")
                .w_full()
                .max_w(s.prefs.column().unwrap_or(f32::INFINITY))
                .h_full()
                .children(actions::pinned_bar(s, p))
                .child(body)
                .children(updates::too_old_bar(s, p))
                .children(shell::paused_bar(s, p))
                .children(shell::threads_bar(s, p))
                .children(outbox::bar(s, p))
                .children(queued_bar::bar(s, p))
                .children(replies_bar::bar(s, p))
                .children(selection_bar::bar(s, p))
                .children(s.chat.as_deref().and_then(|c| actions::reply_bar(s, p, c)))
                // A chat between two bots is read, not written in.
                .child(chat_marks::pair_bar(s, p).unwrap_or_else(|| composer_dock(s, p)));
            let stage = col()
                .key("stage")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .fill(wallpaper::stage_fill(s, p))
                .child(shell::header(s, p))
                .child(match &s.preview {
                    Some(preview) => file_preview::view(p, preview),
                    None => col().key("chat-place").w_full().grow(1.0).min_h(0.0).items_center().child(column),
                })
                .children(s.drop_over.then(|| shell::drop_overlay(p)))
                .on_drop_files(|s: &mut Host, paths: &[PathBuf], tx: &mut Tx| {
                    s.drop_over = false;
                    s.attach(paths);
                    tx.instant();
                })
                .on_drop_hover(|s: &mut Host, over: bool, _: &mut Tx| s.drop_over = over);
            match side {
                Some(side) => row().key("stage-pair").grow(1.0).min_w(0.0).h_full().child(stage).child(side),
                None => stage,
            }
        }
    };
    let window = row()
        .key("window")
        .w_full()
        .h_full()
        .child(shell::sidebar(s, p, leading))
        .child(stage)
        .children(wide.then(|| shell::right_panel(s, p)).flatten());
    el().key("root")
        .w_full()
        .h_full()
        .fill(p.bg_base)
        .children(wallpaper::backdrop(s, p))
        // Bots' faces look at the pointer; aiming them changes nothing the view reads.
        .on_pointer_move_local(|s: &mut Host, at, tx| {
            shell::follow_pointer(s.window_focused.then_some([at.window_x, at.window_y]));
            tx.live_only();
        })
        .on_hover_change(|_: &mut Host, inside, tx| {
            if !inside {
                shell::follow_pointer(None);
                tx.live_only();
            }
        })
        .child(window)
        .children(slash::menu(s, p))
        .children(chat_menu::chats_menu(s, p))
        .children(models::menu(s, p))
        .children(plan_meter::menu(s, p))
        .children(shell::account_menu(s, p))
        .children(palette::view(s, p, cx.window_size().1))
        .children(session_view::overlays(s, p, cx))
        .children(ui::top(s, p))
}

fn arg(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2).find_map(|w| match w {
        [name, value] if name == flag => Some(value.clone()),
        _ => None,
    })
}

fn now_ms() -> i64 {
    // A clock set before 1970 reads as the epoch itself.
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// How the windows rasterise text. Rune's macOS default grows every glyph the way CoreText's font smoothing does, which
/// on the light theme turns dark body text heavy and soft-edged; without that growth the text keeps its design weight
/// and reads crisp, as a web page with `-webkit-font-smoothing: antialiased` does. Other systems keep Rune's default.
fn text_rendering() -> rune::FontSmoothing {
    if cfg!(target_os = "macos") { rune::FontSmoothing::Off } else { rune::FontSmoothing::default() }
}

/// The menu-bar icon: the logo's face as a whole circle, black on clear, which macOS tints for light and dark menu
/// bars. The image is drawn at the bar's height (22 pt), so the 44 px one lands pixel for pixel on a Retina screen; a
/// smaller one would be scaled up and blur.
fn tray_icon() -> rune::TrayIcon {
    let decoded = (|| {
        let png = include_bytes!("../../../assets/icon/trayTemplate@2x.png");
        let mut reader = png::Decoder::new(std::io::Cursor::new(&png[..])).read_info().ok()?;
        let mut pixels = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut pixels).ok()?;
        (frame.color_type == png::ColorType::Rgba && frame.bit_depth == png::BitDepth::Eight).then(|| {
            pixels.truncate(frame.buffer_size());
            (frame.width, frame.height, pixels)
        })
    })();
    // A dot, should the file ever not read.
    let (width, height, pixels) = decoded.unwrap_or_else(|| {
        let dot = (0..16 * 16).flat_map(|i: i32| {
            let (x, y) = (i % 16 - 8, i / 16 - 8);
            if x * x + y * y <= 36 { [0, 0, 0, 255] } else { [0, 0, 0, 0] }
        });
        (16, 16, dot.collect())
    });
    rune::TrayIcon::rgba(width, height, pixels).template(true)
}

/// The Dock's icon. An app bundle names its icon in its Info.plist; run as a bare program, as from a build, the
/// app would get the system's blank one instead. Set once AppKit has finished launching, which sets its own.
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::AllocAnyThread;
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let data = objc2_foundation::NSData::with_bytes(include_bytes!("../../../assets/icon/icon.png"));
    let Some(image) = objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &data) else { return };
    // SAFETY: on the main thread, with an image that lives as long as the app holds it.
    unsafe { objc2_app_kit::NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
}

fn main() {
    // Before the first HTTP client is built: see `relay::install_default_crypto`.
    relay::install_default_crypto();
    let headless = rune::is_headless();
    let spec = AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: ("Inter", "OpenMono"),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("OpenRustBot", (1440.0, 900.0), Host::from_args, view)
    };
    // The window's controls sit in a band as tall as the list's top row, so the traffic lights line up with its
    // buttons.
    let mut app = App::new(spec)
        .titlebar(rune::Titlebar::new(shell::TOP_ROW))
        .gpu_backend(rune::GpuBackend::Metal)
        .font_smoothing(text_rendering())
        .settle_ready(Duration::from_secs(60), Host::ready)
        .on_open_url(Host::link_opened)
        .on_focus(|s: &mut Host, focused, _| {
            s.window_focused = focused;
            if !focused {
                shell::follow_pointer(None);
                COMPOSER_HAD_FOCUS.store(s.edit.focused, std::sync::atomic::Ordering::Relaxed);
            } else if COMPOSER_HAD_FOCUS.swap(false, std::sync::atomic::Ordering::Relaxed)
                && s.screen == panels::Screen::Chat
                && !s.edit.focused
                && !s.front_open()
            {
                // Back in the window, the person writes on where they left off; a field they moved to keeps its focus.
                s.edit.focused = true;
                s.rebuild();
            }
        });
    // Started at sign-in, the app waits in the menu bar without its window, as it does after the window is closed.
    if !headless {
        if login_item::started_at_login() {
            app = app.window_options(rune::WindowOptions { visible: false, ..Default::default() });
        }
        login_item::refresh();
    }
    // Closing the window keeps the app (and its connection) running; the menu bar icon brings it back.
    if !headless {
        app = app.keep_running();
        for item in app_menu::items() {
            app = app.menu_item(item);
        }
        let handle = app.handle();
        let front = handle.clone();
        links::bring_forward_with(move || front.open());
        let quitter = handle.clone();
        updates::quit_with(move || quitter.quit());
        let opener = handle.clone();
        os_notice::start(move |chat| {
            opener.open();
            opener.update(move |s: &mut Host, _| s.open_waiting(&chat));
        });
        let spec = rune::TraySpec::new("openrustbot", "OpenRustBot", tray_icon())
            .tooltip("OpenRustBot")
            .menu(tray_menu::base());
        match rune::Tray::new(spec, move |ev| match ev {
            rune::TrayEvent::Activate { .. } => handle.open(),
            rune::TrayEvent::Menu(id) if id == "open" => handle.open(),
            rune::TrayEvent::Menu(id) if id == "quit" => {
                let quitting = handle.clone();
                handle.update(move |_: &mut Host, _| quitting.quit());
            }
            rune::TrayEvent::Menu(id) => {
                let opener = handle.clone();
                handle.update(move |s: &mut Host, _| {
                    // A question or an update is handled in the window.
                    if id == "waiting" || id == "update" || id == "check-updates" {
                        opener.open();
                    }
                    s.tray_picked(&id);
                });
            }
            _ => {}
        }) {
            Ok(t) => tray_menu::keep(t, tray_menu::base()),
            Err(e) => tracing_note(&format!("menu bar icon failed: {e}")),
        }
    }
    if !headless {
        island::install(&mut app);
        // Only a Mac reads the screen yet (`screen_native`).
        if cfg!(target_os = "macos") {
            app = screen_ask::install(app);
        }
    }
    app.run();
    // A new version that was downloaded and not restarted into goes in now, for the next start.
    if !headless {
        updates::install_on_quit();
    }
}

/// The chat to show when the person has not chosen one: of the chats with bots still in use, the person's own
/// chat talked in last; a routine's chat only when there is no other, and the first one when none has words yet.
fn latest_chat(store: &ChatStore) -> Option<String> {
    let bots = store.bots();
    let live = |c: &&protocol::Chat| c.group.is_none() && bots.iter().any(|b| b.id == c.bot && b.archived != Some(true));
    let chats: Vec<&protocol::Chat> = store.chats().iter().filter(live).collect();
    let own: Vec<&protocol::Chat> = chats.iter().copied().filter(|c| c.routine.is_none() && c.task.is_none() && c.thread_of.is_none() && c.meeting.is_none()).collect();
    let pool = if own.is_empty() { chats } else { own };
    let last = |c: &&protocol::Chat| store.messages(&c.id).last().map_or(0, |m| m.created_at);
    // The first of equals, so a fresh server opens its first chat.
    pool.iter().copied().min_by_key(|c| std::cmp::Reverse(last(c))).map(|c| c.id.clone())
}

/// Keeps what was written in the chat `left` (when anything was) and gives back what was kept for `to`.
fn swap_draft<A>(drafts: &mut std::collections::HashMap<String, (String, Vec<A>)>, left: Option<String>, to: &str, written: String, files: Vec<A>) -> (String, Vec<A>) {
    if let Some(left) = left
        && (!written.trim().is_empty() || !files.is_empty())
    {
        drafts.insert(left, (written, files));
    }
    drafts.remove(to).unwrap_or_default()
}

/// Adds `words` to the draft kept for `chat`, a chat not open now, after what it holds and `between` them; its files
/// stay.
fn add_to_draft<A>(drafts: &mut std::collections::HashMap<String, (String, Vec<A>)>, chat: &str, words: &str, between: &str) {
    let (draft, _) = drafts.entry(chat.to_owned()).or_insert_with(|| (String::new(), vec![]));
    let kept = draft.trim_end();
    *draft = if kept.is_empty() { words.to_owned() } else { format!("{kept}{between}{words}") };
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ChatMessage;

    #[test]
    fn words_for_a_chat_not_open_wait_in_its_draft() {
        let mut drafts = std::collections::HashMap::new();
        add_to_draft(&mut drafts, "a", "dictated", " ");
        assert_eq!(drafts["a"], ("dictated".to_owned(), vec![]));
        drafts.insert("b".into(), ("half a thought  ".into(), vec![7]));
        add_to_draft(&mut drafts, "b", "taken back", "\n\n");
        assert_eq!(drafts["b"], ("half a thought\n\ntaken back".to_owned(), vec![7]));
        // It comes back when the chat is opened.
        assert_eq!(swap_draft(&mut drafts, None, "b", String::new(), vec![]), ("half a thought\n\ntaken back".to_owned(), vec![7]));
    }

    #[test]
    fn a_draft_stays_with_its_chat_and_comes_back_when_it_is_opened_again() {
        let mut drafts = std::collections::HashMap::new();
        assert_eq!(swap_draft(&mut drafts, Some("a".into()), "b", "half a thought".into(), vec![1]), (String::new(), vec![]));
        // Nothing written is nothing kept.
        assert_eq!(swap_draft(&mut drafts, Some("b".into()), "c", "  ".into(), vec![]), (String::new(), vec![]));
        assert_eq!(swap_draft(&mut drafts, Some("c".into()), "a", String::new(), vec![]), ("half a thought".to_owned(), vec![1]));
        assert!(drafts.is_empty());
    }

    #[test]
    fn what_the_model_thinks_never_shows_and_only_a_running_thought_says_it_is_thinking() {
        let store = ChatStore::default();
        let thought = |ended_at| protocol::Part::Thought { text: "The person asks…".into(), started_at: 1, ended_at };
        let answer = protocol::Part::Text { text: "Merhaba".into() };
        let words =
            |parts: &[Part]| parts.iter().any(|p| matches!(p, Part::Reasoning { text, .. } if !text.is_empty()));

        // Saved: the thought is gone, the answer stays.
        let saved = parts(&[thought(Some(2)), answer.clone()], &store, Some(3), false);
        assert!(matches!(saved.as_slice(), [Part::Text { .. }]));

        // Running, still thinking: a thought with no words, so the chat says it is thinking and nothing more.
        let thinking = parts(&[thought(None)], &store, None, false);
        assert!(matches!(thinking.as_slice(), [Part::Reasoning { completed: None, .. }]) && !words(&thinking));

        // Running, the thought over or followed by the answer: nothing of it is left.
        assert!(parts(&[thought(Some(2))], &store, None, false).is_empty());
        assert!(matches!(parts(&[thought(None), answer], &store, None, false).as_slice(), [Part::Text { .. }]));
    }

    #[test]
    fn the_commands_a_bot_runs_stay_out_of_the_chat_and_only_its_answer_shows() {
        let store = ChatStore::default();
        let tool = |status| protocol::Part::Tool { id: "t".into(), name: "bash".into(), status, title: None, error: None };
        let answer = protocol::Part::Text { text: "Disk %96 dolu".into() };

        // Saved: only the answer is left of a turn that ran a command first.
        let saved = parts(&[tool(protocol::ToolStatus::Completed), answer], &store, Some(3), false);
        assert!(matches!(saved.as_slice(), [Part::Text { text }] if text == "Disk %96 dolu"));

        // Running a command, or one that failed: nothing of it shows.
        assert!(parts(&[tool(protocol::ToolStatus::Running)], &store, None, false).is_empty());
        assert!(parts(&[tool(protocol::ToolStatus::Failed)], &store, Some(3), false).is_empty());
    }

    #[test]
    fn an_opened_turn_shows_its_tool_calls_thinking_and_in_between_words() {
        let store = ChatStore::default();
        let all = [
            protocol::Part::Thought { text: "düşünüyor".into(), started_at: 1, ended_at: Some(2) },
            protocol::Part::Text { text: "Bakıyorum.".into() },
            protocol::Part::Tool { id: "t".into(), name: "bash".into(), status: protocol::ToolStatus::Completed, title: Some("df".into()), error: None },
            protocol::Part::Text { text: "Disk %96 dolu".into() },
        ];
        // Folded, the words between the steps stay with the answer; the step and the thinking go.
        let folded = parts(&all, &store, Some(3), false);
        assert!(matches!(folded.as_slice(), [Part::Text { text: a }, Part::Text { text: b }] if a == "Bakıyorum." && b == "Disk %96 dolu"));
        let open = parts(&all, &store, Some(3), true);
        assert!(matches!(open.as_slice(), [Part::Reasoning { .. }, Part::Text { .. }, Part::Tool { .. }, Part::Text { .. }]));
    }

    #[test]
    fn an_opened_turns_failed_step_carries_why_to_its_error_card() {
        let store = ChatStore::default();
        let failed = protocol::Part::Tool { id: "t".into(), name: "bash".into(), status: protocol::ToolStatus::Failed, title: Some("ls".into()), error: Some("ls: nope".into()) };
        let open = parts(&[failed], &store, Some(3), true);
        let [Part::Tool { metadata, .. }] = open.as_slice() else { panic!("{} parts", open.len()) };
        assert_eq!(opencode_kit::model::tool_error(metadata), Some("ls: nope"));
    }

    #[test]
    fn an_opened_turn_names_no_tool_by_its_raw_server_name() {
        let store = ChatStore::default();
        let tool = |name: &str| protocol::Part::Tool {
            id: name.into(),
            name: name.into(),
            status: protocol::ToolStatus::Completed,
            title: None,
            error: None,
        };
        let all = [tool("mcp__openrustbot__bots_list"), tool("mcp__openrustbot__ask_user"), tool("mcp__github__search_issues")];
        let open = parts(&all, &store, Some(3), true);
        assert!(matches!(open.as_slice(), [Part::Tool { name, .. }] if name == "github.search_issues"));
    }

    fn said(id: &str, author: Author, status: MessageStatus) -> protocol::ChatMessage {
        protocol::ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author,
            parts: vec![protocol::Part::Text { text: id.into() }],
            created_at: 1,
            turn: None,
            client_nonce: None,
            status,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn the_window_opens_the_chat_talked_in_last_not_the_first_one() {
        let mut store = ChatStore::default();
        let chat = |id: &str, routine: Option<&str>| protocol::Chat {
            id: id.into(),
            title: id.into(),
            bot: "b".into(),
            routine: routine.map(Into::into),
            ..Default::default()
        };
        let bot = protocol::Bot { id: "b".into(), name: "Claude".into(), ..Default::default() };
        let chats = vec![chat("empty", None), chat("talked", None), chat("routine", Some("r"))];
        store.set_catalog(vec![bot], vec![], chats);
        assert_eq!(latest_chat(&store).as_deref(), Some("empty"), "with no words yet, the first chat");
        let at = |id: &str, chat: &str, created_at: i64| protocol::ChatMessage {
            chat: chat.into(),
            created_at,
            ..said(id, Author::Person { id: "p".into(), name: "Ada".into() }, MessageStatus::Done)
        };
        store.apply(ServerMsg::Message { rev: 1, message: at("m1", "talked", 10) });
        store.apply(ServerMsg::Message { rev: 2, message: at("m2", "routine", 20) });
        assert_eq!(latest_chat(&store).as_deref(), Some("talked"), "a routine's chat only when there is no other");
    }

    fn lines(t: &Transcript) -> Vec<String> {
        t.messages
            .iter()
            .map(|m| match m {
                Message::User { text, .. } => format!("user {text}"),
                Message::Assistant(a) => format!("bot {}{}", a.id, if a.error.is_some() { " !" } else { "" }),
                Message::Notice(Notice { kind: NoticeKind::Text(t), .. }) => format!("line {t}"),
                _ => "other".into(),
            })
            .collect()
    }

    fn person(id: &str, name: &str) -> Author {
        Author::Person { id: id.into(), name: name.into() }
    }

    fn bot(id: &str, name: &str) -> Author {
        Author::Bot { id: id.into(), name: name.into() }
    }

    #[test]
    fn a_bot_message_after_another_starts_a_line_so_the_first_ones_error_shows() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        for m in [
            said("ask", person("me", "Ben"), MessageStatus::Done),
            said("cut", bot("b", "Claude"), MessageStatus::Interrupted),
            said("rest", bot("b", "Claude"), MessageStatus::Done),
            said("run", bot("b", "Claude"), MessageStatus::Done),
        ] {
            store.add_pending(m);
        }
        let t = transcript(&store, "c", &[], Some("me"), None, &|_| false);
        let shown: Vec<String> = lines(&t).into_iter().map(|l| l.replace(session_view::HOST_PART, "")).collect();
        assert_eq!(shown, ["user ask", "bot cut !", "line footer:c:cut", "line Devamı", "bot rest", "line footer:c:rest", "line Yeni cevap", "bot run"]);
    }

    #[test]
    fn a_reply_that_another_follows_keeps_its_buttons_and_emoji_in_a_line_of_its_own() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        for m in [
            said("ask", person("me", "Ben"), MessageStatus::Done),
            protocol::ChatMessage { reaction: Some("👍".into()), ..said("liked", bot("b", "Claude"), MessageStatus::Done) },
            said("answer", bot("b", "Claude"), MessageStatus::Done),
            said("again", person("me", "Ben"), MessageStatus::Done),
            protocol::ChatMessage { reaction: Some("❤️".into()), ..said("last", bot("b", "Claude"), MessageStatus::Done) },
        ] {
            store.add_pending(m);
        }
        let t = transcript(&store, "c", &[], Some("me"), None, &|_| false);
        let shown: Vec<String> = lines(&t).into_iter().map(|l| l.replace(session_view::HOST_PART, "")).collect();
        assert_eq!(shown, ["user ask", "bot liked", "line footer:c:liked", "line Yeni cevap", "bot answer", "user again", "bot last"]);
    }

    #[test]
    fn a_chat_with_two_bots_names_each_and_someone_elses_message_names_them() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        for m in [
            said("hi", person("ada", "Ada"), MessageStatus::Done),
            said("one", bot("a", "Claude"), MessageStatus::Done),
            said("two", bot("b", "Muhasebe"), MessageStatus::Done),
            said("mine", person("me", "Ben"), MessageStatus::Done),
        ] {
            store.add_pending(m);
        }
        let t = transcript(&store, "c", &[], Some("me"), None, &|_| false);
        let shown: Vec<String> = lines(&t).into_iter().map(|l| l.replace(session_view::HOST_PART, "")).collect();
        assert_eq!(shown, ["user Ada:\nhi", "line who:a:Claude", "bot one", "line footer:c:one", "line who:b:Muhasebe", "bot two", "user mine"]);
    }

    #[test]
    fn a_bots_own_chat_names_only_other_bots_and_a_chat_between_two_bots_names_both() {
        crate::text::for_tests();
        let shown = |row: protocol::Chat| {
            let mut store = ChatStore::default();
            store.apply(ServerMsg::Chat { rev: 0, chat: row });
            for m in [
                said("ask", person("me", "Ben"), MessageStatus::Done),
                said("own", bot("k", "Kahya"), MessageStatus::Done),
                said("copy", bot("m", "Mimar"), MessageStatus::Done),
            ] {
                store.add_pending(m);
            }
            let t = transcript(&store, "c", &[], Some("me"), None, &|_| false);
            lines(&t).into_iter().map(|l| l.replace(session_view::HOST_PART, "")).collect::<Vec<_>>()
        };
        let own = protocol::Chat { id: "c".into(), bot: "k".into(), ..Default::default() };
        assert_eq!(shown(own.clone()), ["user ask", "bot own", "line footer:c:own", "line who:m:Mimar", "bot copy"]);
        let between = protocol::Chat { bot: "m".into(), from_bot: Some("k".into()), ..own };
        assert_eq!(shown(between), ["user ask", "line who:k:Kahya", "bot own", "line footer:c:own", "line who:m:Mimar", "bot copy"]);
    }

    #[test]
    fn the_chat_dates_its_first_message_and_any_after_an_hour_and_marks_the_first_new_one() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        let at = |m: ChatMessage, created_at: i64| ChatMessage { created_at, ..m };
        for m in [
            at(said("ask", person("me", "Ben"), MessageStatus::Done), 0),
            at(said("soon", bot("b", "Claude"), MessageStatus::Done), 60_000),
            at(said("later", bot("b", "Claude"), MessageStatus::Done), 2 * 3_600_000),
        ] {
            store.add_pending(m);
        }
        let marks = Marks { now: 2 * 3_600_000, first_new: Some("later".into()) };
        let t = transcript(&store, "c", &[], Some("me"), Some(&marks), &|_| false);
        let shown: Vec<String> = lines(&t).into_iter().map(|l| l.replace(session_view::HOST_PART, "")).collect();
        let day = |ms| format!("line day:{}", shell::day_label(ms, 2 * 3_600_000));
        assert_eq!(shown, [day(0), "user ask".into(), "bot soon".into(), "line footer:c:soon".into(), day(2 * 3_600_000), "line new".into(), "line Yeni cevap".into(), "bot later".into()]);
        assert!(needs_day(None, 5) && !needs_day(Some(0), 3_600_000) && needs_day(Some(0), 3_600_001));
    }
}
