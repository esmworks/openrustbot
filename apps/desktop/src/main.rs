//! The OpenRustBot desktop app: one chat with a server, drawn by `session-view`.
//!
//! A background thread keeps the server connection (`client::connect`) and hands events to the window
//! through `inbox`, waking it. The window applies them to a `client::ChatStore` and draws the store as a
//! `session-view` transcript (`transcript`): that function is the only place that knows both shapes.
//!
//! Server: with `OPENRUSTBOT_URL`, that server, its key from `OPENRUSTBOT_ACCESS_KEY` or the `access-key` file in
//! `OPENRUSTBOT_DATA_DIR`. Without it, the server last opened from the list of servers (`servers`), or local mode:
//! the server running on the data folder (`OPENRUSTBOT_DATA_DIR`, else the platform's app data folder) is joined,
//! or `openrustbot-server` next to this program (`OPENRUSTBOT_SERVER_BIN`; a development build also takes the one in
//! its checkout's `target`, see `client::local::server_bin`) is started there as a process of its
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
//! the menu of the open bot's chats (`chats:icon` and `chats:snooze` with that part open), `--open log` the open chat's action log, `--open exchanges` its lines of messages between two bots opened, `--open side:<title>` that chat beside the one on screen, `--open models` (or `models:<provider>`) the model menu, `--open plan` the plan's usage under its button, `--open file:<id>:<name>` a file sent in the open chat in the pane beside it (`--select <words>` selecting them on its pages, `--zoom <percent>` shown at that size), `models:effort` with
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
mod type_look;
mod sub_agents;
mod bot_mail;
mod second_yes;
mod conversation_reviews;
mod browser_profiles;
mod table_copy;
mod outbox;
mod queued_bar;
mod chat_bars;
mod connect_starter;
mod routine_arrivals;
mod mac_denied;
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
mod office_ocr;
mod office_pages;
mod office_sheet;
mod office_text;
mod office_view;
mod chat_marks;
mod chat_look;
mod chat_menu;
mod chat_notes;
mod side_chat;
mod discover;
mod discover_apps;
mod discover_client;
mod discover_service;
mod discover_bots;
mod discover_skills;
mod logos;
mod library;
mod library_folders;
mod mascots;
mod new_bot;
mod doing;
mod find;
mod talk;
mod bot_index;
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
mod live_voices;
mod defaults;
mod read_aloud;
mod reply_more;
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
mod routine_recipients;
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
mod host_chat;
mod inbox;
mod local_server;
mod session_host;
mod window;
use inbox::*;
use local_server::*;
use session_host::*;
use window::*;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use std::time::Duration;

use client::{Api, ChatStore, Endpoint, Update};
use opencode_kit::model::{Assistant, Attachment, Message, Part, Transcript};
use protocol::{Author, MessageStatus, ServerMsg};
use rune::{App, AppSpec, Cx, El, Key, KeyEvent, Mods, TextEdit, Tx, Waker, col, el, row};
use rune_knobs::Knobs;
use session_view::composer::{ComposerHost, dock as composer_dock};
use session_view::dock::{Dock, DockHost};
use session_view::palette::{Pal, pal};
use session_view::{TimelineHost, ViewState};
use crate::text::{plural, t};
#[cfg(test)]
use opencode_kit::model::{Notice, NoticeKind};
#[cfg(test)]
use talk::{Marks, needs_day, transcript};

/// The largest file the server takes (`server::files::MAX_BYTES`).
const MAX_FILE: u64 = 25 << 20;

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
    code_wrap: chat_look::CodeWraps,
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
    /// What `talk` and the side chat's transcript were built from, so a drain of only a running turn's news rebuilds
    /// that turn alone (`talk`).
    talk_kept: Option<talk::Kept>,
    side_kept: Option<talk::Kept>,
    /// Each bot's chats and the cards they wait on, as of the store's last change.
    bot_index: bot_index::Kept,
    /// The chat as Find reads it: without the lines drawn as cards, whose ids and sizes no one sees.
    findable: Transcript,
    /// The first bot message that came after the person last read the chat open on screen, as it was when they
    /// opened it: the line over it stays while they read on, and replies written meanwhile come under it.
    first_new: Option<(String, String)>,
    /// The chat on screen when last looked, so coming back to it from a page counts as coming onto it.
    entered: Option<String>,
    /// The chat "New chat" last made, while nothing is written in it: pressing it again opens this one.
    new_chat: Option<String>,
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
    /// A second chat open beside the one on screen, and the window as last drawn: its width and its text size.
    side: Option<side_chat::Side>,
    window: std::cell::Cell<shell::Room>,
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
    /// The bot whose page shows one part of its settings on a page of its own, and which part.
    bot_part: Option<(String, botpage::layout::Part)>,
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
            code_wrap: chat_look::CodeWraps::new(),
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
            talk: Transcript::default(),
            talk_kept: None,
            side_kept: None,
            bot_index: Default::default(),
            findable: Transcript::default(),
            first_new: None,
            entered: None,
            new_chat: None,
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
            window: Default::default(),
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
            bot_part: None,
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

    fn rebuild(&mut self) {
        self.rebuild_with(false);
    }

    /// `rebuild`; `only_live` when all that came since the last one was the running turns' news.
    fn rebuild_with(&mut self, only_live: bool) {
        self.side_check();
        self.rebuild_talk(only_live);
        self.version += 1;
        self.sync_secret();
        self.desk_sync();
        self.keys_sync();
        self.exit_sync();
        self.this_mac_sync();
        #[cfg(target_os = "macos")]
        self.engine_sync();
    }

    /// For headless checks: the opening screen (it outlasts the first answer) is gone, the sent message has its
    /// answer, and an open panel has what it reads.
    fn ready(&self) -> bool {
        let Some(chat) = self.chat.as_deref() else { return false };
        if arriving::shown(self) || !self.connected || self.switching || self.settings.server_busy {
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
        // The chat waits for the pictures and videos it shows, the account menu to know whether this computer's server runs.
        if self.media.fetching() || (self.account_menu && self.settings.here_running.is_none()) {
            return false;
        }
        if !setup::ready(self) {
            return false;
        }
        if arg("--open").is_some_and(|m| m.starts_with("file:"))
            && !(self.preview.as_ref().is_some_and(file_preview::shown) && office_pages::selection_shown(self))
        {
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
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(office_ocr::RECOGNIZE_PAGE) {
        office_ocr::serve(args.get(2..).unwrap_or_default());
        return;
    }
    // Before the first HTTP client is built: see `relay::install_default_crypto`.
    relay::install_default_crypto();
    let headless = rune::is_headless();
    let spec = AppSpec {
        fonts: rune_theme_opencode::FONTS,
        families: type_look::FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("OpenRustBot", (1440.0, 900.0), Host::from_args, botpage::picture::drawn)
    };
    // The window's controls sit in a band as tall as the list's top row, so the traffic lights line up with its
    // buttons.
    let mut app = App::new(spec)
        .titlebar(rune::Titlebar::new(shell::TOP_ROW))
        .gpu_backend(rune::GpuBackend::Metal)
        .font_smoothing(type_look::text_rendering())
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
            let mut hidden = rune::WindowOptions::default();
            hidden.visible = false;
            app = app.window_options(hidden);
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
        assert!(matches!(thinking.as_slice(), [Part::Reasoning { completed, .. }] if completed.is_none()) && !words(&thinking));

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
        let [Part::Tool(tool)] = open.as_slice() else { panic!("{} parts", open.len()) };
        assert_eq!(tool.payload.summary().error(), Some("ls: nope"));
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
        assert!(matches!(open.as_slice(), [Part::Tool(tool)] if tool.name == "github.search_issues"));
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
                Message::Assistant(a) => format!("bot {}{}", a.id, if a.error().is_some() { " !" } else { "" }),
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
        assert_eq!(shown, ["user ask", "bot cut !", "line footer:c:cut", "line Devamı", "bot rest", "line footer:c:rest", "bot run"]);
    }

    #[test]
    fn a_reply_after_a_failed_or_stopped_one_keeps_a_line_so_that_ones_error_stays_under_it() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        for m in [
            said("ask", person("me", "Ben"), MessageStatus::Done),
            said("broke", bot("b", "Claude"), MessageStatus::Failed),
            said("halted", bot("b", "Claude"), MessageStatus::Stopped),
            said("fine", bot("b", "Claude"), MessageStatus::Done),
        ] {
            store.add_pending(m);
        }
        let t = transcript(&store, "c", &[], Some("me"), None, &|_| false);
        let shown: Vec<String> = lines(&t).into_iter().map(|l| l.replace(session_view::HOST_PART, "")).collect();
        assert_eq!(shown, ["user ask", "bot broke !", "line footer:c:broke", "line Yeni cevap", "bot halted !", "line footer:c:halted", "line Yeni cevap", "bot fine"]);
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
        assert_eq!(shown, ["user ask", "bot liked", "line footer:c:liked", "bot answer", "user again", "bot last"]);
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
    fn the_chat_dates_its_first_message_and_any_after_a_quiet_spell_and_marks_the_first_new_one() {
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
        assert_eq!(shown, [day(0), "user ask".into(), "bot soon".into(), "line footer:c:soon".into(), day(2 * 3_600_000), "line new".into(), "bot later".into()]);
        assert!(needs_day(None, 5) && !needs_day(Some(0), 15 * 60_000 - 1) && needs_day(Some(0), 15 * 60_000));
    }
}
