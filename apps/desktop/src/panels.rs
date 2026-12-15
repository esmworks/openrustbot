//! The screens beside the chat: a bot's panel (its settings, who it is shared with, its notes and routines) and the
//! parts of the app's settings that read from the server (the model providers codezal bots use, the person's own notes, pairing a
//! phone, people and signed-in devices; `settings` lays them out).
//! Each change goes to the server at once; lists come back through the live feed (bots, routines) or are read
//! again after the change (notes, providers, devices).

use super::{Host, Incoming};
use crate::text::{plural, t};
use protocol::{BotShare, ShareLevel};
use rune::tok::type_;
use rune::{Color, El, TextEdit, col, el, row, text, text_input};
use session_view::palette::Pal;

/// What the main area shows.
#[derive(Clone, PartialEq, Default)]
pub enum Screen {
    #[default]
    Chat,
    Bot(String),
    /// The page that makes a bot: the bot's page with nothing written yet.
    NewBot,
    /// The page that makes a group chat (none) or changes who is in one.
    Group(Option<String>),
    Settings,
    /// A routine's page, or a new routine's (`Host::routine_page`).
    Routine,
    /// A page of the list's bottom bar.
    Tool(crate::today::Tool),
}

/// A bot's page: the fields as they are being written, and its notes as last read. A new bot has no id yet.
#[derive(Default)]
pub struct BotPanel {
    pub bot: String,
    pub name: TextEdit,
    /// The object face picked, when the face is one.
    pub face: Option<String>,
    /// An emoji written instead of a face; it wins over the face while it is there.
    pub emoji: TextEdit,
    /// The colour picked, `#rrggbb`; none keeps the one taken from the bot's id.
    pub color: Option<String>,
    pub description: TextEdit,
    /// The group the bot goes in; none keeps it ungrouped.
    pub group: Option<String>,
    /// A new group to make and put the bot in, over the one picked.
    pub new_group: TextEdit,
    pub model: TextEdit,
    pub instructions: TextEdit,
    /// What runs it; none takes the server's default. Chosen only when the bot is made.
    pub engine: Option<String>,
    pub manager: bool,
    /// The bot has a browser of its own (the switch on the page, saved with it).
    pub browser: bool,
    /// The image the bot's computer is made from (empty: the server's default).
    pub computer_image: TextEdit,
    /// The folder the bot works in, as a full path on the server's computer; empty for its own.
    pub project_dir: TextEdit,
    /// The voice its replies are read aloud in; none for this computer's voice for the app's language.
    pub voice: Option<String>,
    pub voice_open: bool,
    /// The address of a document the instructions come from; empty for written ones.
    pub instructions_url: TextEdit,
    /// The manager bot it reports to; none for no one.
    pub reports_to: Option<String>,
    pub reports_to_open: bool,
    /// Who looks at a step while its approval card waits: `claude`, or none.
    pub reviewer: Option<String>,
    pub reviewer_open: bool,
    /// What is being written to add to the bot's allow list and to its always-ask list (Approvals; each add or
    /// remove is sent at once, so there is no copy of the lists here to go stale).
    pub allow_rule: TextEdit,
    pub ask_rule: TextEdit,
    /// What is being written to add to the bot's block list.
    pub block_rule: TextEdit,
    /// What is being written to add to the folders the bot keeps as they are.
    pub locked_dir: TextEdit,
    /// Whether the server can run a computer, once read.
    pub computer_status: Option<protocol::ComputerStatus>,
    /// What the bot keeps for itself to come back to.
    pub follow_ups: Option<Vec<protocol::FollowUp>>,
    /// The bot's steps that need two people's yes, and the rule being written for it.
    pub second: Option<protocol::SecondRules>,
    pub second_rule: TextEdit,
    /// The bot's mail address, and the name being written for it.
    pub mailbox: Option<protocol::BotMailbox>,
    pub mail_name: TextEdit,
    /// What its owner asks of its conversations with guests, and the latest looks.
    pub reviews: crate::conversation_reviews::Reviews,
    /// The tables the bot keeps its data in, and the one open under them.
    pub tables: Option<Vec<protocol::BotTable>>,
    pub table_open: Option<crate::tables::TableOpen>,
    /// Where a table box whose table has closed writes to, so its edit has somewhere to go.
    pub table_spare: TextEdit,
    /// The advanced settings are unfolded.
    pub advanced: bool,
    /// How hard its model thinks, one of [`protocol::EFFORTS`]; none leaves it to the model.
    pub effort: Option<String>,
    /// The Claude account it runs on and its backups.
    pub accounts: crate::accounts::BotAccounts,
    /// The browser profile it is on (`own`, or a named one's id); none for its owner's shared one.
    pub browser_profile: Option<String>,
    pub browser_profile_open: bool,
    /// The owner's named browser profiles, once read.
    pub browser_profiles: Option<Vec<protocol::BrowserProfile>>,
    /// A bot being made asks before a step; one that exists sends its mode as it is picked.
    pub ask_first: bool,
    /// A bot being made shows a plan to approve before it changes anything (Claude only).
    pub plan_first: bool,
    /// Which of the page's lists is open.
    pub engine_open: bool,
    pub model_open: bool,
    pub effort_open: bool,
    pub approval_open: bool,
    /// Which way of giving the bot a face is shown: 0 the figures, 1 the drawn shapes, 2 a picture, 3 a description.
    pub avatar_tab: usize,
    /// The place list is open.
    pub place_open: bool,
    /// The share list open, by the row's key (`all` or a person's id).
    pub share_open: Option<String>,
    /// A save or a making is on its way, so a second press does not send it again.
    pub busy: bool,
    pub shares: Vec<BotShare>,
    pub notes: Option<protocol::Notes>,
    pub note: TextEdit,
    /// The bot's spending limits and what it spent, once read; only its owner and the server's managers get them.
    pub limits: Option<protocol::Limits>,
    pub limit_day: TextEdit,
    pub limit_month: TextEdit,
    pub limit_turn: TextEdit,
    /// The bot's Telegram link once read (`Some(None)`: not connected); only the bot's owner gets it.
    pub telegram: Option<Option<protocol::TelegramLink>>,
    pub telegram_token: TextEdit,
    pub telegram_qr: Option<crate::telegram::Qr>,
    /// The chat app whose setup is open under its row, by its key; one at a time.
    pub chat_app_open: Option<&'static str>,
    /// The bot's Slack, Discord and Teams links, read the same way.
    pub slack: ChatAppPanel,
    pub discord: ChatAppPanel,
    pub teams: ChatAppPanel,
}

/// One chat app's link once read (`Some(None)`: not connected) and the tokens being typed.
#[derive(Default)]
pub struct ChatAppPanel {
    pub link: Option<Option<protocol::ChatAppLink>>,
    pub token: TextEdit,
    pub app_token: TextEdit,
    /// Teams: the Azure bot's App ID and tenant.
    pub app_id: TextEdit,
    pub tenant: TextEdit,
}

/// A section of the settings.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    Profile,
    #[default]
    General,
    Providers,
    Services,
    Memory,
    Connections,
    Vault,
    WhatsApp,
    Notices,
    Routines,
    Groups,
    People,
    Usage,
    Connection,
    Import,
    About,
    ThisMac,
}

/// The settings screen.
#[derive(Default)]
pub struct Settings {
    pub tab: Tab,
    /// The address a calendar app reads the coming routine runs from; None until loaded.
    pub routine_feed: Option<protocol::RoutineFeed>,
    /// The changes to who may do what, for a manager of the server; None until read (or for one who may not).
    pub access_changes: Option<protocol::AccessChanges>,
    /// Bringing a backup of the earlier Leaf Bot app over.
    pub import: crate::leafbot_import::Import,
    /// The person's name, picture and what they tell their bots.
    pub profile: crate::profile_page::Form,
    /// An invite to the account for someone the server has without one.
    pub invite: crate::person_invite::Form,
    /// What is typed in the search over the sections.
    pub find: TextEdit,
    /// The name of a group being added.
    pub group_name: TextEdit,
    pub providers: Option<Vec<protocol::Provider>>,
    /// The other coding agents the server can run, and which are installed on it.
    pub agents: Option<Vec<protocol::AgentInfo>>,
    /// The provider whose key is being written.
    pub provider: Option<String>,
    pub key: TextEdit,
    pub base_url: TextEdit,
    pub notes: Option<protocol::Notes>,
    pub note: TextEdit,
    /// How the person's bots keep notes.
    pub memory: Option<protocol::MemorySettings>,
    /// Which provider and model make pictures and videos; `None` until read, and on a server without the setting.
    pub media: Option<protocol::MediaSettings>,
    /// The latest changes to the person's notes, read with the Memory page.
    pub note_history: Option<protocol::NoteHistory>,
    /// When the person's routines run in the days ahead.
    pub upcoming: Option<protocol::UpcomingRuns>,
    /// The person's routines whose runs need a look.
    pub routines_health: Option<protocol::RoutinesHealth>,
    /// Routines that need a look and were opened since, so their bot's mark goes; one that recovers is forgotten, so
    /// a later failure marks it again.
    pub routines_looked: std::collections::BTreeSet<String>,
    /// When the list of routines that need a look was last asked for, Unix milliseconds.
    pub routines_health_at: i64,
    /// The routines list shows only those that need a look.
    pub routines_needing_look: bool,
    /// The routines "Pause all" switched off that are still off, which "Resume paused" puts back.
    pub routines_held: Vec<String>,
    /// How far ahead the days of the routines look, once the person picked; see `routine_days::span`.
    pub upcoming_days: u32,
    /// The gaps the person's bots flagged, the one being answered, and its answer as written.
    pub memory_flags: Option<protocol::MemoryFlags>,
    pub flag_answering: Option<String>,
    pub flag_answer: TextEdit,
    /// Whom the person's bots mail without a card; None until read.
    pub mail: Option<protocol::MailSettings>,
    /// What is being written to add to that list.
    pub mail_recipient: TextEdit,
    /// The server's mail relay, for a manager; None for anyone else.
    pub mail_relay: Option<protocol::MailRelay>,
    /// The server's check of its own data, once a manager asked for it; `doctor_busy` while one runs.
    pub doctor: Option<protocol::DoctorReport>,
    pub doctor_busy: bool,
    /// The person's rules for all their bots, and what is being written to add to each list.
    pub person_rules: Option<protocol::PersonRules>,
    pub person_rule_block: TextEdit,
    pub person_rule_ask: TextEdit,
    pub person_rule_allow: TextEdit,
    /// Why the last check did not come back (an older server has none).
    pub doctor_error: Option<String>,
    pub mail_domain: TextEdit,
    /// The relay's secret just made, shown until the page is left.
    pub mail_secret: Option<protocol::MailSecret>,
    /// The keys scripts ask the person's bots with; None until read.
    pub ask_keys: Option<Vec<protocol::AskKey>>,
    pub ask_key_name: TextEdit,
    /// The key just made, whose secret is shown this once.
    pub ask_key_made: Option<protocol::MadeAskKey>,
    /// What the person's other assistants have set up on this computer; None until they look.
    pub assistants: Option<crate::assistant_import::Found>,
    /// The pairing link, the QR code's side in modules and its dark modules, row by row.
    pub pair: Option<(String, usize, Vec<bool>)>,
    pub sessions: Option<Vec<protocol::ServerSession>>,
    /// The person's phones for notices and their muted bots.
    pub push: Option<protocol::PushDevices>,
    /// Which of the General tab's lists is open, by its key.
    pub select_open: Option<&'static str>,
    /// Whether Genel's Gelişmiş part is unfolded.
    pub general_advanced: bool,
    /// The form adding a server, while open: its address or pairing link, its key, and whether it is being
    /// checked.
    pub server_form: bool,
    pub server_address: TextEdit,
    pub server_key: TextEdit,
    pub server_busy: bool,
    /// Whether this computer's server runs, asked when the Bağlantı page opens; `None` until it answers.
    pub here_running: Option<bool>,
    /// The openrustbot.com account's sign-in and servers.
    pub openrustbot: crate::openrustbot::Form,
    pub usage: crate::usage::Usage,
    pub connect: crate::connect::Connect,
    /// The server's sign-ins to the subscriptions.
    pub subs: crate::subscriptions::Subs,
    /// The Claude accounts besides the server's own sign-in.
    pub accounts: crate::accounts::Accounts,
    /// The server's own settings, for the model choices at the top of Providers; read by whoever manages it.
    pub server: Option<protocol::ServerSettings>,
    pub defaults: crate::defaults::Defaults,
    /// The models the person's AI services use, as being written.
    pub services: crate::ai_services::Services,
    /// The person's WhatsApp accounts.
    pub whatsapp: crate::whatsapp::Form,
}

/// What a panel's request brought back.
pub enum Loaded {
    /// The chat made for a question asked about the screen, or why it was not, with the question and its files.
    ScreenAsk(Result<protocol::Chat, String>, String, Vec<opencode_kit::model::Attachment>),
    /// A folder that became a team space: the list turns to the team's side, where it now is.
    SpaceFromFolder(protocol::Group),
    /// News of the app's own updates.
    Updates(crate::updates::Event),
    /// Messages found for what ⌘K was given.
    MessageHits(String, Vec<protocol::MessageHit>),
    /// The search for these words failed.
    MessageHitsFailed(String),
    Notes(Option<String>, protocol::Notes),
    Providers(Vec<protocol::Provider>),
    /// The named browser profiles, with the one just made, for the page to pick.
    BrowserProfiles(Vec<protocol::BrowserProfile>, Option<String>),
    Memory(protocol::MemorySettings),
    NoteHistory(protocol::NoteHistory),
    Upcoming(protocol::UpcomingRuns),
    /// The person's routines that need a look.
    RoutinesHealth(protocol::RoutinesHealth),
    /// A copy of a routine, made off.
    RoutineCopied(protocol::Routine),
    /// A routine's finding hidden or mended, and its health after it.
    FindingDone(String, protocol::RoutineHealth, protocol::FindingAction),
    MemoryFlags(protocol::MemoryFlags),
    Mail(protocol::MailSettings),
    /// The person's profile; none from a server too old to keep one.
    Profile(Option<protocol::MyProfile>),
    /// The profile read again because another device changed it.
    ProfileElsewhere(Option<protocol::MyProfile>),
    ProfileSaved(protocol::MyProfile),
    /// The person's picture as a data URL.
    ProfilePhoto(Option<String>),
    /// Why a change to the profile failed.
    ProfileFailed(String),
    /// The invite for this person went out.
    PersonInvited(String),
    PersonInviteFailed(String),
    /// Someone taken off the server, by id.
    PersonRemoved(String),
    /// Someone's role on the server changed.
    PersonRole(String, protocol::account::Role),
    /// The person's WhatsApp accounts.
    WhatsApp(Vec<protocol::WhatsAppStatus>),
    /// One WhatsApp account, linking or changed.
    WhatsAppLink(protocol::WhatsAppStatus),
    /// The chats of a WhatsApp account, by its id.
    WhatsAppChats(String, Vec<protocol::WhatsAppChat>),
    /// The messages bots wrote that wait to be sent.
    WhatsAppDrafts(Vec<protocol::WhatsAppDraft>),
    /// A WhatsApp change that failed, and why.
    WhatsAppFailed(String),
    Voice(protocol::VoiceSettings),
    Media(protocol::MediaSettings),
    /// A picture or a video in the chat, fetched to be shown there (`chat_media`).
    Shown(String, crate::chat_media::Shown),
    /// The words of a dictation, or why there are none, with the chat it was started in.
    Dictated(Option<String>, Result<String, String>),
    Agents(Vec<protocol::AgentInfo>),
    Connections(protocol::Connections),
    /// The list after a connection was added: the form closes.
    ConnectionAdded(protocol::Connections),
    Vault(protocol::VaultKeys),
    Push(protocol::PushDevices),
    /// The keys after one was kept: the form closes.
    VaultKeyAdded(protocol::VaultKeys),
    VaultLogins(protocol::VaultLogins),
    VaultContacts(protocol::ContactList),
    VaultContactSaved(protocol::ContactList),
    VaultCards(protocol::PaymentCardList),
    VaultCardSaved(protocol::PaymentCardList),
    VaultApis(protocol::ApiDocumentList),
    VaultApiSaved(protocol::ApiDocumentList),
    DatabaseEncryption(protocol::DatabaseEncryption),
    VaultManagers(protocol::PasswordManagerList),
    /// The list after a manager was connected, and why it was refused when it was.
    VaultManagerSaved(protocol::PasswordManagerList, Option<String>),
    /// The sign-ins after one was kept: the form closes.
    VaultLoginSaved(protocol::VaultLogins),
    /// A passwords file read for the vault: its name, its text, and what it would bring.
    VaultImportPreview(String, String, protocol::VaultImportResult),
    VaultImportFailed(String),
    /// A picture was taken as the background.
    Wallpaper(bool),
    /// A picture was not taken, and why.
    WallpaperRefused(String),
    VaultImported(protocol::VaultImportResult, protocol::VaultLogins),
    /// The server's last import of a Leaf Bot backup.
    LeafbotImport(protocol::LeafbotImport),
    /// Sending a backup or starting its import failed, and why.
    LeafbotImportFailed(String),
    Sessions(Vec<protocol::ServerSession>),
    Pair(protocol::account::PairCode),
    /// A line to show at the top of the panel: what was done, or why it was not.
    Said(String),
    /// The bot's computer as a wake or a change of control left it.
    Computer(protocol::ComputerState),
    /// A wake or a change of control did not go through, and why.
    ComputerFailed(String),
    /// How the connection of the screen opened under this id stands.
    ScreenLink(u64, crate::computer::LinkState),
    /// What decides whether the server's setup comes up (`setup`).
    SetupRead(crate::setup::SetupRead),
    /// The browser opened under this id is on the bot's computer, so the computer's screen shows it.
    BrowserOnComputer(u64),
    /// What the server said of the bot's browser that the screen opened under this id shows.
    BrowserSaid(u64, protocol::computer::BrowserSays),
    /// The library of a bot's chats with this person.
    Library(String, protocol::Library),
    /// The bot's computer as the server saw it after the screen opened under this id dropped (none when it did not
    /// answer), and whether the screen had been live, so it is opened again once if the computer still runs.
    ScreenChecked(u64, Option<protocol::ComputerState>, bool),
    /// A bot as its page saved it.
    Saved(protocol::Bot),
    /// Why the group chat page was not saved.
    GroupRefused(String),
    /// Why a bot's page was not saved, and a folder the save made before it failed.
    Refused(String, Option<String>),
    /// A bot as it was archived.
    Archived(protocol::Bot),
    /// A bot as a menu of the list changed it.
    Bot(protocol::Bot),
    /// A bot moved to the other engine from the model menu: its chats start new sessions.
    EngineMoved(protocol::Bot),
    /// The models of Claude or of a provider, for the model menu.
    Models(String, protocol::ModelList),
    /// A bot's other chats deleted from the list.
    ChatsDeleted(String, Vec<String>),
    /// A chat's place in the list changed: the chat, the note to say, and the change that undoes it.
    ChatPlaced(protocol::Chat, Option<String>, Option<protocol::EditChat>),
    /// A chat made to open beside the one on screen.
    Beside(protocol::Chat),
    /// A bot paused or resumed from the list.
    Paused(protocol::Bot),
    /// Bots as they were pinned or ordered in the list.
    Places(Vec<protocol::BotPlace>),
    /// A bot archived from the list's menu, which a note can bring back.
    ArchivedFromList(protocol::Bot),
    /// Folders as they were renamed or moved.
    Groups(Vec<protocol::Group>),
    /// A new folder, and the bot moved into it.
    Folder(protocol::Group, Option<protocol::Bot>),
    GroupGone(String),
    /// Why a change made from the list did not happen: the note at the bottom says it, as the list has no line.
    Failed(String),
    /// A change whose result comes back through the feed.
    Done,
    /// A message of chat `.0` taken back, and its words for the composer.
    Rewound(String, String),
    /// What a routine button did, for the note at the bottom.
    Told(String),
    /// The routines "Pause all" switched off, which its note's Undo switches on again.
    RoutinesPaused(Vec<String>),
    /// The routines "Pause all" switched off that are still off.
    RoutinesHeld(Vec<String>),
    /// A routine's run started from a list of routines: the chat it writes in, which opens, and the note.
    RunStarted(Option<String>, String),
    /// A routine's latest runs, and how its last 30 days went.
    Runs(String, Vec<protocol::RoutineRun>, protocol::RoutineHealth, Vec<protocol::RoutineTrial>),
    /// A routine's trial, just started.
    Trial(protocol::RoutineTrial),
    RoutineSaved(protocol::Routine),
    /// A routine whose outside address was made, made anew or taken away.
    Webhook(protocol::Routine),
    /// The routine calendar's address, made, renewed or taken away.
    RoutineFeed(protocol::RoutineFeed),
    /// Changes to who may do what; added after those shown when `true` (older ones asked for).
    AccessChanges(protocol::AccessChanges, bool),
    /// A routine's saved versions, the newest first.
    Versions(String, Vec<protocol::RoutineVersion>),
    RoutineGone(String),
    Skills(String, Vec<protocol::Skill>),
    /// The skills bots proposed to the person.
    Suggestions(Vec<protocol::SkillSuggestion>),
    Today(protocol::Today),
    BotLimits(String, protocol::Limits),
    Telegram(String, Option<protocol::TelegramLink>),
    ComputerStatus(String, protocol::ComputerStatus),
    ChatApp(String, crate::chatapps::App, Option<protocol::ChatAppLink>),
    /// The usage report and the server's settings, for Settings › Kullanım.
    Usage(protocol::UsageReport, protocol::ServerSettings),
    /// The server's own settings, read or just saved.
    ServerSettings(protocol::ServerSettings),
    /// The audio of a reply to read aloud, by the reply, or why there is none.
    Spoken(String, Result<std::path::PathBuf, String>),
    Catalog(protocol::Catalog),
    StarterAdded(protocol::Created),
    /// A connection made from Keşfet, the list after it, and what to tell the person.
    AppConnected(protocol::Connections, String, Option<String>),
    /// A skill's instructions, read for its page in Keşfet.
    SkillText(protocol::SkillText),
    /// A new skill written into the bots picked.
    SkillWritten(protocol::SkillText, Vec<String>),
    /// What giving a skill to a bot did, for the note at the bottom.
    /// What giving a skill did, and the bot it went to.
    SkillGiven(String, String),
    DiscoverFailed(String),
    Tasks(Vec<protocol::Task>),
    Meetings(Vec<protocol::Meeting>),
    /// A meeting as the server has it now, with its transcript.
    MeetingOpened(protocol::Meeting),
    MeetingGone(String),
    /// The meetings page reads again while minutes are being written.
    MeetingsPoll,
    Subscriptions(Vec<protocol::subscription::Subscription>),
    SubscriptionsPoll,
    Accounts(Vec<protocol::AiAccount>),
    AccountFailed(String),
    /// A subscription's request failed: why.
    SubscriptionFailed(String),
    /// A bot's open follow-ups.
    FollowUps(String, Vec<protocol::FollowUp>),
    MailRelay(protocol::MailRelay),
    AskKeys(Vec<protocol::AskKey>),
    /// What the person's other assistants have set up on this computer.
    Assistants(crate::assistant_import::Found),
    AskKeyMade(protocol::MadeAskKey, Vec<protocol::AskKey>),
    Doctor(Result<protocol::DoctorReport, String>),
    PersonRules(protocol::PersonRules),
    MailSecret(protocol::MailSecret, protocol::MailRelay),
    Mailbox(String, protocol::BotMailbox),
    SecondRules(String, protocol::SecondRules),
    /// A rewind, and what it did to the bot's files.
    RewoundFiles(String, String, Vec<protocol::RewoundFile>, Vec<protocol::RewoundRoutine>),
    /// What a bot's owner asks of its guests' conversations, and the latest looks.
    Reviews(String, protocol::BotReview, Vec<protocol::ConversationReview>),
    /// A bot's tables.
    BotTables(String, Vec<protocol::BotTable>),
    /// The tables of the routine's bot, for its table trigger to choose from.
    RoutineTables(String, Vec<protocol::BotTable>),
    RoutineWatchTools(String, Vec<crate::routine_watch_tool::Choice>),
    /// The person's WhatsApp accounts, for a routine's WhatsApp trigger.
    RoutineWhatsApp(Vec<protocol::WhatsAppStatus>),
    /// A page of an open table's rows.
    /// A table's rows, read for what was looked for in it then.
    TableOpened(protocol::TableRows, String),
    /// A cell the server refused: the rows as it keeps them, and why.
    TableFailed(protocol::TableRows, String, String),
    /// A row added, with the rows read again and its id.
    RowAdded(protocol::TableRows, String),
    Apps(Vec<protocol::PageApp>),
    /// The apps after one was saved: the list, and a word that it was.
    AppSaved(Vec<protocol::PageApp>),
    FilePreview(crate::file_preview::Preview),
    TaskSaved(protocol::Task),
    TaskGone(String),
    /// A server that answered with the key it was given, and the name it knows the person by.
    ServerAdded(crate::servers::Remote, String),
    /// Why a server was not added, or not opened.
    ServerRefused(String),
    /// Whether this computer's server runs, and the line to say when it was just asked to stop.
    HereRunning(bool, Option<String>),
    /// What the openrustbot.com account answered.
    Openrustbot(crate::openrustbot::Event),
}

pub(crate) fn edit(text: &str) -> TextEdit {
    TextEdit::new(text)
}

/// The time zone a new routine runs in: the computer's own.
pub(crate) fn local_zone() -> String {
    if let Ok(tz) = std::env::var("TZ")
        && !tz.is_empty()
    {
        return tz.trim_start_matches(':').to_owned();
    }
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.to_str().and_then(|s| s.split("zoneinfo/").nth(1)).map(str::to_owned))
        .unwrap_or_else(|| "UTC".into())
}

impl Host {
    /// Runs a panel's request; a failure becomes the panel's line.
    pub(crate) fn job(&self, work: impl std::future::Future<Output = anyhow::Result<Loaded>> + Send + 'static) {
        self.spawn(async move {
            Some(Incoming::Panel(match work.await {
                Ok(loaded) => loaded,
                Err(e) => Loaded::Said(t!("panels_failed", error = format!("{e:#}"))),
            }))
        });
    }

    pub(crate) fn apply_loaded(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::Notes(None, notes) => self.settings.notes = Some(notes),
            Loaded::Notes(Some(bot), notes) => {
                if bot == self.bot_panel.bot {
                    self.bot_panel.notes = Some(notes);
                }
            }
            Loaded::Providers(list) => self.settings.providers = Some(list),
            Loaded::Profile(mine) => self.profile_loaded(mine),
            Loaded::ProfileElsewhere(mine) => self.profile_elsewhere(mine),
            Loaded::ProfileSaved(mine) => self.profile_saved(mine),
            Loaded::ProfilePhoto(url) => self.profile_photo_loaded(url),
            Loaded::ProfileFailed(why) => self.profile_failed(why),
            Loaded::PersonInvited(person) => self.person_invited(person),
            Loaded::PersonInviteFailed(why) => self.person_invite_failed(why),
            Loaded::PersonRemoved(person) => self.person_removed(&person),
            Loaded::PersonRole(person, role) => self.person_role_set(&person, role),
            Loaded::Memory(m) => {
                self.services_from_memory(&m);
                self.settings.memory = Some(m);
            }
            Loaded::Mail(m) => self.settings.mail = Some(m),
            Loaded::NoteHistory(h) => self.settings.note_history = Some(h),
            Loaded::Upcoming(u) => self.settings.upcoming = Some(u),
            Loaded::RoutinesHealth(list) => self.routines_health_loaded(list),
            Loaded::RoutineCopied(r) => self.routine_copied(r),
            Loaded::FindingDone(routine, health, action) => self.finding_done(routine, health, action),
            Loaded::MemoryFlags(f) => self.settings.memory_flags = Some(f),
            Loaded::Voice(v) => {
                self.services_from_voice(&v);
                self.voice_loaded(v);
            }
            Loaded::Shown(key, shown) => self.media_arrived(key, shown),
            Loaded::Media(m) => {
                self.services_from_media(&m);
                self.settings.media = Some(m);
            }
            Loaded::WhatsApp(links) => self.whatsapp_loaded(links),
            Loaded::WhatsAppLink(status) => self.whatsapp_link_loaded(status),
            Loaded::WhatsAppChats(link, chats) => self.whatsapp_chats_loaded(link, chats),
            Loaded::WhatsAppDrafts(drafts) => self.whatsapp_drafts_loaded(drafts),
            Loaded::WhatsAppFailed(why) => self.whatsapp_failed(why),
            Loaded::Dictated(chat, heard) => self.voice_heard(chat, heard),
            Loaded::Agents(list) => self.settings.agents = Some(list),
            Loaded::Connections(list) => self.settings.connect.list = Some(list),
            Loaded::ConnectionAdded(list) => {
                let f = &mut self.settings.connect;
                f.list = Some(list);
                f.adding = crate::connect::Adding::Nothing;
                f.token = TextEdit::new("").secure();
                f.client_secret = TextEdit::new("").secure();
            }
            Loaded::Vault(keys) => self.settings.connect.keys = Some(keys),
            Loaded::VaultLogins(list) => self.settings.connect.logins.list = Some(list),
            Loaded::VaultContacts(list) => self.settings.connect.contacts.list = Some(list),
            Loaded::VaultContactSaved(list) => self.vault_contact_saved(list),
            Loaded::VaultCards(list) => self.settings.connect.payment.list = Some(list),
            Loaded::VaultCardSaved(list) => self.vault_card_saved(list),
            Loaded::VaultApis(list) => self.settings.connect.apis.list = Some(list),
            Loaded::VaultApiSaved(list) => self.vault_api_saved(list),
            Loaded::DatabaseEncryption(state) => self.settings.connect.seal = Some(state),
            Loaded::VaultManagers(list) => self.settings.connect.managers.list = Some(list),
            Loaded::VaultManagerSaved(list, refused) => self.vault_manager_saved(list, refused),
            Loaded::VaultLoginSaved(list) => self.vault_login_saved(list),
            Loaded::VaultImportPreview(name, csv, preview) => self.vault_import_preview(name, csv, preview),
            Loaded::VaultImportFailed(why) => self.vault_import_failed(why),
            Loaded::Wallpaper(on) => self.wallpaper_taken(on),
            Loaded::WallpaperRefused(why) => self.wallpaper_refused(why),
            Loaded::VaultImported(done, list) => self.vault_imported(done, list),
            Loaded::LeafbotImport(shown) => self.leafbot_import_loaded(shown),
            Loaded::LeafbotImportFailed(why) => self.leafbot_import_failed(why),
            Loaded::Push(push) => self.settings.push = Some(push),
            Loaded::VaultKeyAdded(keys) => {
                let f = &mut self.settings.connect;
                f.keys = Some(keys);
                f.key_form = false;
                f.key_editing = None;
                f.key_secret = TextEdit::new("").secure();
            }
            Loaded::Sessions(list) => self.settings.sessions = Some(list),
            Loaded::Pair(code) => {
                let link = code.to_link();
                match qrcode::QrCode::new(link.as_bytes()) {
                    Ok(qr) => {
                        let dark = qr.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
                        self.settings.pair = Some((link, qr.width(), dark));
                    }
                    Err(e) => self.said = Some(t!("panels_qr_failed", error = e)),
                }
            }
            Loaded::Said(line) => self.said = Some(line),
            Loaded::Computer(state) => self.computer_loaded(state),
            Loaded::ComputerFailed(words) => self.computer_failed(words),
            Loaded::ScreenLink(id, state) => self.screen_link(id, state),
            Loaded::BrowserOnComputer(id) => self.browser_on_computer(id),
            Loaded::BrowserSaid(id, says) => self.browser_said(id, says),
            Loaded::Library(bot, library) => self.library_loaded(bot, library),
            Loaded::ScreenChecked(id, state, was_live) => self.screen_checked(id, state, was_live),
            Loaded::Refused(why, folder) => self.refused(why, folder),
            Loaded::GroupRefused(why) => self.group_refused(why),
            Loaded::Saved(bot) => self.saved(bot),
            Loaded::Archived(bot) => self.archived(bot),
            Loaded::Bot(bot) => self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot }),
            Loaded::EngineMoved(bot) => {
                let name = crate::models::label(self, &bot);
                self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot });
                self.say(t!("panels_engine_moved", model = name), None);
            }
            Loaded::Models(source, list) => {
                self.model_lists.insert(source, Some(list));
            }
            Loaded::Paused(bot) => self.paused_from_list(bot),
            Loaded::ChatsDeleted(bot, chats) => self.chats_deleted(bot, chats),
            Loaded::ChatPlaced(chat, said, back) => self.chat_placed(chat, said, back),
            Loaded::Beside(chat) => self.made_beside(chat),
            Loaded::ScreenAsk(made, words, files) => self.screen_ask_made(made, words, files),
            Loaded::Places(places) => self.store.put_places(places),
            Loaded::ArchivedFromList(bot) => self.archived_from_list(bot),
            Loaded::SpaceFromFolder(group) => self.space_from_folder(group),
            Loaded::Groups(groups) => {
                for group in groups {
                    self.store.apply(protocol::ServerMsg::Group { rev: 0, group });
                }
            }
            Loaded::Folder(group, bot) => {
                self.store.apply(protocol::ServerMsg::Group { rev: 0, group });
                if let Some(bot) = bot {
                    self.store.apply(protocol::ServerMsg::Bot { rev: 0, bot });
                }
            }
            Loaded::GroupGone(id) => self.store.apply(protocol::ServerMsg::GroupDeleted { rev: 0, id }),
            Loaded::Failed(why) => self.say(why, None),
            Loaded::Done => {}
            Loaded::Rewound(chat, words) => self.rewound(&chat, words),
            Loaded::RewoundFiles(chat, words, files, routines) => {
                let said: Vec<String> = [crate::actions::files_put_back(&files), crate::actions::routines_put_back(&routines)].into_iter().flatten().collect();
                self.said = (!said.is_empty()).then(|| said.join(" "));
                self.rewound(&chat, words);
            }
            Loaded::Told(words) => self.say(words, None),
            Loaded::RoutinesPaused(ids) if ids.is_empty() => self.say(t!("settings_routines_none_on"), None),
            Loaded::RoutinesPaused(ids) => {
                self.settings.routines_held = ids.clone();
                self.say(plural!("settings_routines_paused", ids.len()), Some(crate::ui::Undo::Routines(ids)));
            }
            Loaded::RoutinesHeld(ids) => self.settings.routines_held = ids,
            Loaded::RunStarted(chat, words) => {
                self.say(words, None);
                if let Some(chat) = chat {
                    self.select(&chat);
                }
            }
            Loaded::Runs(routine, runs, health, trials) => self.runs_loaded(routine, runs, health, trials),
            Loaded::Trial(trial) => self.trial_loaded(trial),
            Loaded::RoutineSaved(r) => self.routine_saved(r),
            Loaded::Webhook(r) => self.webhook_changed(r),
            Loaded::RoutineFeed(feed) => self.settings.routine_feed = Some(feed),
            Loaded::AccessChanges(page, older) => match (&mut self.settings.access_changes, older) {
                (Some(shown), true) => {
                    shown.changes.extend(page.changes);
                    shown.more = page.more;
                }
                _ => self.settings.access_changes = Some(page),
            },
            Loaded::Versions(id, list) => self.versions_loaded(id, list),
            Loaded::RoutineGone(id) => self.routine_gone(id),
            Loaded::Skills(bot, list) => self.skills_loaded(bot, list),
            Loaded::Suggestions(list) => {
                // A form left open on a proposal that was answered has nothing to save any more.
                if self.suggestion_form.as_ref().is_some_and(|f| !list.iter().any(|s| s.id == f.id)) {
                    self.suggestion_form = None;
                }
                self.suggestions = list;
            }
            Loaded::Today(day) => self.today = Some(day),
            Loaded::MessageHits(query, hits) => self.message_hits_loaded(query, hits),
            Loaded::MessageHitsFailed(query) => {
                self.message_hits_loaded(query, Vec::new());
                self.message_hits_failed = true;
            }
            Loaded::Usage(report, settings) => self.usage_loaded(report, settings),
            Loaded::ServerSettings(settings) => self.server_settings_loaded(settings),
            Loaded::Spoken(id, made) => self.spoken(id, made),
            Loaded::BotLimits(bot, limits) => {
                if self.bot_panel.bot == bot {
                    let text = |v: Option<f64>| edit(&v.map(|v| format!("{v:.2}")).unwrap_or_default());
                    self.bot_panel.limit_day = text(limits.today.limit_usd);
                    self.bot_panel.limit_month = text(limits.month.limit_usd);
                    self.bot_panel.limit_turn = text(limits.turn_limit_usd);
                    self.bot_panel.limits = Some(limits);
                }
            }
            Loaded::Telegram(bot, link) => self.telegram_loaded(bot, link),
            Loaded::ComputerStatus(bot, status) => {
                self.desk.available.set(Some(status.available));
                if self.bot_panel.bot == bot {
                    self.bot_panel.computer_status = Some(status);
                }
            }
            Loaded::ChatApp(bot, app, link) => self.chat_app_loaded(bot, app, link),
            Loaded::Catalog(c) => self.discover.catalog = Some(c),
            Loaded::StarterAdded(made) => self.starter_added(made),
            Loaded::AppConnected(list, id, words) => self.app_connected(list, id, words),
            Loaded::SkillText(text) => self.discover.skills.text = Some(text),
            Loaded::SkillWritten(skill, to) => self.skill_written(skill, to),
            Loaded::SkillGiven(words, bot) => self.skill_given(words, bot),
            Loaded::DiscoverFailed(why) => self.discover_failed(why),
            Loaded::Tasks(list) => self.tasks_loaded(list),
            Loaded::Meetings(list) => self.meetings_loaded(list),
            Loaded::MeetingOpened(m) => self.meeting_opened(m),
            Loaded::MeetingGone(id) => self.meeting_gone(id),
            Loaded::MeetingsPoll => self.meetings_poll(),
            Loaded::Subscriptions(list) => self.subscriptions_loaded(list),
            Loaded::SubscriptionsPoll => self.subscriptions_poll(),
            Loaded::Accounts(list) => self.accounts_loaded(list),
            Loaded::BrowserProfiles(list, made) => self.browser_profiles_loaded(list, made),
            Loaded::AccountFailed(why) => self.account_failed(why),
            Loaded::SubscriptionFailed(why) => self.subscription_failed(why),
            Loaded::FollowUps(bot, list) => {
                if self.bot_panel.bot == bot {
                    self.bot_panel.follow_ups = Some(list);
                }
            }
            Loaded::MailRelay(relay) => self.mail_relay_loaded(relay),
            Loaded::AskKeys(keys) => self.ask_keys_loaded(keys),
            Loaded::Assistants(found) => self.assistants_found(found),
            Loaded::AskKeyMade(made, keys) => self.ask_key_made(made, keys),
            Loaded::PersonRules(r) => self.settings.person_rules = Some(r),
            Loaded::Doctor(report) => {
                self.settings.doctor_busy = false;
                match report {
                    Ok(r) => {
                        self.settings.doctor = Some(r);
                        self.settings.doctor_error = None;
                    }
                    Err(why) => self.settings.doctor_error = Some(why),
                }
            }
            Loaded::MailSecret(made, relay) => self.mail_secret_made(made, relay),
            Loaded::Mailbox(bot, mailbox) => self.bot_mailbox_loaded(bot, mailbox),
            Loaded::SecondRules(bot, list) => self.second_rules_loaded(bot, list),
            Loaded::Reviews(bot, asked, looks) => self.reviews_loaded(bot, asked, looks),
            Loaded::BotTables(bot, list) => self.tables_loaded(bot, list),
            Loaded::RoutineTables(bot, list) => self.routine_tables_loaded(bot, list),
            Loaded::RoutineWatchTools(bot, list) => self.routine_watch_tools_loaded(bot, list),
            Loaded::RoutineWhatsApp(links) => self.routine_whatsapp_loaded(links),
            Loaded::TableOpened(rows, query) => self.table_opened(rows, query),
            Loaded::TableFailed(rows, query, why) => {
                self.table_opened(rows, query);
                self.say(t!("ui_failed", error = why), None);
            }
            Loaded::RowAdded(rows, id) => self.row_added(rows, id),
            Loaded::Apps(list) => self.apps_loaded(list),
            Loaded::FilePreview(preview) => self.file_fetched(preview),
            Loaded::AppSaved(list) => {
                self.apps_loaded(list);
                self.say(t!("apps_saved"), None);
            }
            Loaded::TaskSaved(task) => self.task_saved(task),
            Loaded::TaskGone(id) => self.task_gone(id),
            Loaded::ServerAdded(remote, me) => self.server_added(remote, me),
            Loaded::ServerRefused(why) => self.server_refused(why),
            Loaded::HereRunning(running, said) => {
                self.settings.here_running = Some(running);
                if said.is_some() {
                    self.said = said;
                }
            }
            Loaded::Openrustbot(event) => self.openrustbot_event(event),
            Loaded::Updates(event) => self.updates_event(event),
            Loaded::SetupRead(read) => self.setup_read(read),
        }
    }

    pub(crate) fn open_bot(&mut self, id: &str) {
        self.mark_seen();
        let Some(bot) = self.store.bots().iter().find(|b| b.id == id) else { return };
        let avatar = bot.avatar.as_deref().unwrap_or("").trim();
        let face = avatar.strip_prefix("object:").map(str::to_owned);
        // A bot with a drawn shape opens on the shapes, and one with an emoji on the emoji, where its pick is shown.
        let avatar_tab = match &face {
            Some(id) => usize::from(!crate::mascots::is_one(id)),
            None if !avatar.is_empty() => 2,
            None => 0,
        };
        self.bot_panel = BotPanel {
            bot: bot.id.clone(),
            name: edit(&bot.name),
            emoji: edit(if face.is_some() { "" } else { avatar }),
            color: bot.color.clone(),
            description: edit(bot.description.as_deref().unwrap_or("")),
            face,
            group: bot.group.clone().filter(|g| self.store.groups().iter().any(|x| x.id == *g)),
            engine: bot.engine.clone(),
            manager: bot.manager == Some(true),
            browser: bot.browser == Some(true),
            computer_image: edit(bot.computer_image.as_deref().unwrap_or("")),
            project_dir: edit(bot.project_dir.as_deref().unwrap_or("")),
            voice: bot.voice.clone(),
            reports_to: bot.reports_to.clone(),
            reviewer: bot.reviewer.clone(),
            instructions_url: edit(bot.instructions_doc.as_ref().map_or("", |d| d.url.as_str())),
            model: edit(bot.model.as_deref().unwrap_or("")),
            effort: bot.effort.clone(),
            accounts: crate::accounts::BotAccounts::of(bot),
            browser_profile: bot.browser_profile.clone(),
            instructions: edit(bot.instructions.as_deref().unwrap_or("")),
            shares: bot.shares.clone(),
            avatar_tab,
            ..Default::default()
        };
        self.screen = Screen::Bot(id.to_owned());
        self.account_menu = false;
        self.chats_menu = false;
        self.model_menu = None;
        self.said = None;
        self.load_notes(Some(id.to_owned()));
        self.load_accounts();
        self.load_browser_profiles();
        self.load_bot_limits(id.to_owned());
        self.load_telegram(id.to_owned());
        self.load_computer_status(id.to_owned());
        self.read_form_models();
        self.load_follow_ups(id.to_owned());
        self.load_bot_mailbox(id.to_owned());
        self.load_second_rules(id.to_owned());
        self.load_reviews(id.to_owned());
        self.load_tables(id.to_owned());
        for app in crate::chatapps::App::ALL {
            self.load_chat_app(id.to_owned(), app);
        }
    }

    /// Read quietly: a bot that is someone else's has none to show, which is not worth a line.
    fn load_bot_limits(&self, bot: String) {
        let api = self.api.clone();
        self.job(async move {
            Ok(match api.bot_limits(&bot).await {
                Ok(l) => Loaded::BotLimits(bot, l),
                Err(_) => Loaded::Done,
            })
        });
    }

    pub(crate) fn save_bot_limits(&mut self) {
        let f = &self.bot_panel;
        let read = |t: &TextEdit| -> Result<f64, String> {
            let v = t.text.trim().trim_start_matches('$').replace(',', ".");
            if v.is_empty() {
                return Ok(0.0);
            }
            v.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).ok_or_else(|| t!("panels_not_an_amount", value = t.text.trim()))
        };
        let (daily, monthly, turn) = match (read(&f.limit_day), read(&f.limit_month), read(&f.limit_turn)) {
            (Ok(d), Ok(m), Ok(t)) => (d, m, t),
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
                self.said = Some(e);
                return;
            }
        };
        let (api, bot) = (self.api.clone(), f.bot.clone());
        self.job(async move {
            let limits = protocol::SetLimits { daily_limit_usd: Some(daily), monthly_limit_usd: Some(monthly), turn_limit_usd: Some(turn) };
            let l = api.set_bot_limits(&bot, &limits).await?;
            Ok(Loaded::BotLimits(bot, l))
        });
        self.said = Some(t!("panels_limit_saved").into());
    }

    pub(crate) fn open_settings(&mut self) {
        self.mark_seen();
        self.screen = Screen::Settings;
        self.account_menu = false;
        // A search left from the last visit would hide sections the person did not filter out this time.
        self.settings.find = TextEdit::new("");
        self.said = None;
        self.settings.provider = None;
        // Providers opens on its list, not on the Claude page left open last time.
        self.settings.accounts.managing = false;
        self.load_notes(None);
        self.load_profile();
        self.load_memory_settings();
        self.load_mail_settings();
        crate::person_rules::load(self);
        self.settings.mail_secret = None;
        self.load_mail_relay();
        self.settings.ask_key_made = None;
        self.load_ask_keys();
        self.settings.doctor = None;
        self.settings.doctor_error = None;
        self.load_voice_settings();
        crate::ai_services::load_media(self);
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Providers(api.providers().await?)) });
        self.load_sessions();
        self.load_usage();
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::RoutineFeed(api.routine_feed().await?)) });
        let api = self.api.clone();
        let days = crate::routine_days::span(self);
        self.job(async move { Ok(Loaded::Upcoming(api.upcoming_runs(days).await?)) });
        self.load_routines_health();
        self.load_access_changes(None);
    }

    /// Read quietly: only the server's managers may, and the others have nothing to be told.
    pub(crate) fn load_access_changes(&self, before: Option<i64>) {
        let api = self.api.clone();
        self.spawn(async move { api.access_changes(before).await.ok().map(|page| Incoming::Panel(Loaded::AccessChanges(page, before.is_some()))) });
    }

    /// A new address for the routine calendar (the old one stops working), or none.
    pub(crate) fn routine_feed(&mut self, make: bool) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::RoutineFeed(if make { api.new_routine_feed().await? } else { api.drop_routine_feed().await? })) });
    }

    pub(crate) fn load_notes(&self, bot: Option<String>) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Notes(bot.clone(), api.notes(bot.as_deref()).await?)) });
    }

    fn load_sessions(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Sessions(api.sessions().await?.sessions)) });
    }

    pub(crate) fn share_level(&self, person: Option<&str>) -> Option<ShareLevel> {
        self.bot_panel.shares.iter().find(|s| s.person.as_deref() == person).map(|s| s.level)
    }

    pub(crate) fn set_share(&mut self, person: Option<String>, level: Option<ShareLevel>) {
        let shares = &mut self.bot_panel.shares;
        shares.retain(|s| s.person != person);
        if let Some(level) = level {
            shares.push(BotShare { person, level });
        }
        let body = protocol::BotShares { shares: shares.clone() };
        let (api, bot) = (self.api.clone(), self.bot_panel.bot.clone());
        self.job(async move {
            api.set_bot_shares(&bot, &body).await?;
            Ok(Loaded::Said(t!("panels_share_saved").into()))
        });
    }

    pub(crate) fn add_note(&mut self, bot: Option<String>) {
        let field = if bot.is_some() { &mut self.bot_panel.note } else { &mut self.settings.note };
        let text = field.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        *field = TextEdit::new("");
        let api = self.api.clone();
        self.job(async move {
            api.new_note(bot.as_deref(), &protocol::NewNote { text, essential: false }).await?;
            Ok(Loaded::Notes(bot.clone(), api.notes(bot.as_deref()).await?))
        });
    }

    pub(crate) fn note_essential(&self, bot: Option<String>, id: String, essential: bool) {
        let api = self.api.clone();
        self.job(async move {
            api.edit_note(&id, &protocol::EditNote { essential: Some(essential), ..Default::default() }).await?;
            Ok(Loaded::Notes(bot.clone(), api.notes(bot.as_deref()).await?))
        });
    }

    pub(crate) fn forget_note(&self, bot: Option<String>, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.forget_note(&id).await?;
            Ok(Loaded::Notes(bot.clone(), api.notes(bot.as_deref()).await?))
        });
    }

    pub(crate) fn routine(&self, id: String, what: &'static str) {
        let api = self.api.clone();
        let enabled = self.store.routines().iter().find(|r| r.id == id).is_some_and(|r| r.enabled);
        self.act(async move {
            let said = match what {
                "run" => api.run_routine(&id).await.map(|_| t!("panels_routine_started")),
                _ => {
                    let change = protocol::EditRoutine { enabled: Some(!enabled), ..Default::default() };
                    api.edit_routine(&id, &change).await.map(|_| if enabled { t!("panels_routine_off") } else { t!("panels_routine_on") })
                }
            }?;
            Ok(Loaded::Told(said.into()))
        });
    }

    /// Switches off every routine that is on, with a note whose Undo switches the same ones on again.
    pub(crate) fn pause_all_routines(&self) {
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::RoutinesPaused(api.pause_all_routines().await?)) });
    }

    pub(crate) fn resume_routines(&mut self, ids: Vec<String>) {
        // Those put back are no longer held; the list is read again with the routines' health.
        self.settings.routines_held.retain(|id| !ids.is_empty() && !ids.contains(id));
        let api = self.api.clone();
        self.act(async move {
            // None named: those "Pause all" switched off, which the server keeps, also days later.
            let resumed = api.resume_routines(&ids).await?;
            Ok(Loaded::Told(if resumed.is_empty() { t!("settings_routines_none_paused").to_owned() } else { plural!("settings_routines_resumed", resumed.len()) }))
        });
    }

    /// Starts a run of the routine from a list of them and opens the chat it writes in (the bot's main chat or the
    /// routine's own, as the server chose), where the run and what it gives show.
    pub(crate) fn run_routine_in_chat(&self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            let run = api.run_routine(&id).await?;
            Ok(Loaded::RunStarted(run.chat, t!("panels_routine_started").into()))
        });
    }

    pub(crate) fn save_provider(&mut self) {
        let Some(id) = self.settings.provider.take() else { return };
        let key = Some(self.settings.key.text.trim().to_owned()).filter(|k| !k.is_empty());
        let base_url = Some(self.settings.base_url.text.trim().to_owned()).filter(|u| !u.is_empty());
        self.settings.key = TextEdit::new("").secure();
        let api = self.api.clone();
        self.job(async move {
            api.set_provider(&id, &protocol::SetProvider { key, base_url }).await?;
            Ok(Loaded::Providers(api.providers().await?))
        });
    }

    pub(crate) fn delete_provider(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.delete_provider(&id).await?;
            Ok(Loaded::Providers(api.providers().await?))
        });
    }

    pub(crate) fn pair(&self) {
        let api = self.api.clone();
        self.job(async move {
            match api.pair_code().await {
                Ok(code) => Ok(Loaded::Pair(code)),
                // A server only on this computer has no address a phone can reach.
                Err(e) => Ok(Loaded::Said(t!("panels_phone_unreachable", error = format!("{e:#}")))),
            }
        });
    }

    pub(crate) fn end_session(&self, id: String) {
        let api = self.api.clone();
        self.job(async move {
            api.end_session(&id).await?;
            Ok(Loaded::Sessions(api.sessions().await?.sessions))
        });
    }
}

pub(crate) fn faint(p: &Pal, words: impl Into<String>) -> El {
    text(words.into()).color(p.faint).wrap()
}

/// A labelled field; `lines` lets it grow to several lines.
pub(crate) fn field(p: &Pal, key: &str, label: &str, value: &TextEdit, lines: bool, get: fn(&mut Host) -> &mut TextEdit) -> El {
    let mut input = text_input(value, type_::BODY).key(format!("{key}-input")).label(label.to_owned()).color(p.text).placeholder(label, p.faint).on_edit(get);
    if !lines {
        input = input.single_line();
    }
    // The field takes the box's width, never its text's, so a long value (a pasted key) scrolls under the caret
    // and is cut at the box's padding instead of running past the border.
    let value = row().key(format!("{key}-value")).w_full().min_w(0.0).clip_rounded(0.0).child(input.grow(1.0).shrink().min_w(0.0));
    col()
        .key(key.to_owned())
        .w_full()
        .gap(4.0)
        .child(text(label.to_owned()).font(type_::LABEL).color(p.muted))
        .child(el().key(format!("{key}-box")).w_full().px(10.0).py(8.0).radius(6.0).fill(p.layer2).border(1.0, p.border_muted).child(value))
}

/// A choice that shows whether it is the one made.
pub(crate) fn choice(p: &Pal, key: &str, label: &str, on: bool) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .px(10.0)
        .py(5.0)
        .radius(6.0)
        .fill(if on { p.row_active } else { Color::TRANSPARENT })
        .border(1.0, if on { p.border } else { p.border_muted })
        .hover(p.hover)
        .child(text(label.to_owned()).font(type_::LABEL).color(if on { p.text } else { p.muted }))
}

pub(crate) fn line(key: String) -> El {
    row().key(key).w_full().gap(8.0).py(4.0).center_y()
}

pub(crate) fn schedule_words(schedule: &protocol::Schedule) -> String {
    use protocol::Schedule::*;
    match schedule {
        Hourly { minute } => t!("panels_hourly", minute = format!("{minute:02}")),
        Daily { time } => t!("panels_daily", time = time),
        Weekdays { time } => t!("panels_weekdays", time = time),
        Weekly { days, time } => plural!("panels_weekly", days.len(), time = time),
        Weeks { weeks, time, .. } => t!("panels_weeks", weeks = weeks, time = time),
        Monthly { day, time } => t!("panels_monthly", day = day, time = time),
        Interval { minutes, .. } => plural!("panels_interval", *minutes),
        Cron { expr } => t!("panels_cron", expr = expr),
        Once { at } => t!("panels_once", at = at.replace('T', " ")),
        Manual {} => t!("panels_manual").into(),
        _ => t!("panels_unknown_schedule").into(),
    }
}

/// A QR code, a row at a time, each run of one colour one box.
pub(crate) fn qr(width: usize, dark: &[bool]) -> El {
    let m = 5.0;
    let mut grid = col().key("qr").padding(4.0 * m).fill(Color::WHITE);
    for y in 0..width {
        let mut r = row().key(format!("qr-{y}")).h(m);
        let mut x = 0;
        while x < width {
            // A cell the code does not reach is drawn light.
            let dark_at = |x: usize| dark.get(y * width + x).copied().unwrap_or(false);
            let (d, start) = (dark_at(x), x);
            while x < width && dark_at(x) == d {
                x += 1;
            }
            r = r.child(el().w((x - start) as f32 * m).h(m).fill(if d { Color::BLACK } else { Color::WHITE }));
        }
        grid = grid.child(r);
    }
    grid
}
