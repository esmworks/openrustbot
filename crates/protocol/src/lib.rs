//! The contract between the server and its clients.
//!
//! Commands go over HTTP JSON (`/api/...`); changes reach the clients over one WebSocket per client. Every
//! lasting change carries a global, increasing `rev`, so a client that reconnects asks only for what it
//! missed (`subscribe { since }`). Text that is being written (`delta`) carries no `rev`; the saved message
//! that ends the turn replaces it.
//!
//! Every tagged enum has an `Unknown` variant (`#[serde(other)]`), so an older client keeps reading a newer
//! server. It is left out of the JSON schema, because the Swift generator adds its own.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Version of this contract. Clients compare it with their own `MIN_SERVER`.
pub const PROTOCOL_VERSION: &str = "0.1.0";
/// The oldest client version this server still talks to, sent in `hello`.
pub const MIN_APP: &str = "0.1.0";

/// The WebSocket path.
pub const WS_PATH: &str = "/api/ws";

/// From the server to a client, over the WebSocket.
// A bot is the largest of the messages and most are bots or chats; boxing it would change every place that reads one.
#[allow(clippy::large_enum_variant)]
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum ServerMsg {
    /// The first message after `subscribe`: the `rev` of the last change it sends this client now (or `since`, when
    /// none), so a client knows when it has caught up. The changes after `since` follow, then the live stream. A
    /// client drops its live turn when it gets `hello`, since a snapshot follows.
    #[serde(rename = "hello")]
    Hello { rev: u64, min_app: String, server_version: String },
    /// A saved message, new or changed. `about` says what the answer that ends a turn is news of, a routine's run or
    /// the person's own words: the chat alone does not tell, as they may write in it while a run goes on. `hushed` says
    /// a bot's message is no news for the person, so no notice is made of it: it is for another bot, a trial's, or not
    /// yet the end of the work.
    #[serde(rename = "message")]
    Message {
        rev: u64,
        message: ChatMessage,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<NoticeKind>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hushed: bool,
    },
    /// A turn started; carries no `rev`.
    #[serde(rename = "turn.started")]
    TurnStarted { chat: String, turn: String, bot: String },
    /// Text added to the turn; carries no `rev`.
    #[serde(rename = "delta")]
    Delta { chat: String, turn: String, text: String },
    /// Words added to what the bot thinks before it answers or acts; carries no `rev`. When the turn's last part
    /// is an open `thought` they are added to it, otherwise a new one starts at `at`. The next `delta` or `tool`
    /// closes it.
    #[serde(rename = "thought")]
    Thought { chat: String, turn: String, text: String, at: i64 },
    /// A tool call of the turn started or ended, or the bot said what it does with it; carries no `rev`.
    #[serde(rename = "tool")]
    Tool {
        chat: String,
        turn: String,
        id: String,
        name: String,
        status: ToolStatus,
        /// What the bot said it does with the call ("Checking the disk space"), once it has said so.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Why the call failed, in its tool's words and shortened, when it failed and the tool said why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A message was saved while the turn ran, and stands after what the turn wrote until then: its place is put in the
    /// turn's parts by [`turn_parts::place`]. Follows the message; carries no `rev`.
    #[serde(rename = "turn.placed")]
    TurnPlaced { chat: String, turn: String, message: String },
    /// To a client that connects while a turn runs: the parts written so far, in order.
    #[serde(rename = "turn.snapshot")]
    TurnSnapshot { chat: String, turn: String, bot: String, parts: Vec<Part> },
    /// A bot, new or changed (an archived bot has `archived: true`).
    #[serde(rename = "bot")]
    Bot { rev: u64, bot: Bot },
    /// A group of the sidebar, new or changed.
    #[serde(rename = "group")]
    Group { rev: u64, group: Group },
    /// A group was removed; its bots are ungrouped (a `bot` event follows for each).
    #[serde(rename = "group.deleted")]
    GroupDeleted { rev: u64, id: String },
    /// A chat, new or changed.
    #[serde(rename = "chat")]
    Chat { rev: u64, chat: Chat },
    /// A routine, new or changed (also after each run: its last and next run).
    #[serde(rename = "routine")]
    Routine { rev: u64, routine: Box<Routine> },
    #[serde(rename = "routine.deleted")]
    RoutineDeleted { rev: u64, id: String },
    /// A bot is no longer shared with the person; their chats with it stay, to read.
    #[serde(rename = "bot.unshared")]
    BotUnshared { rev: u64, id: String },
    /// A card, new or changed: shown, answered, closed. Its turn has a `card` part where it shows.
    #[serde(rename = "card")]
    Card { rev: u64, card: Box<Card> },
    /// Where `person` keeps these bots in their sidebar, changed; only that person is sent it.
    #[serde(rename = "places")]
    Places { rev: u64, person: String, places: Vec<BotPlace> },
    /// `person` deleted these chats, with their messages, cards and files; only that person is sent it.
    #[serde(rename = "chats.deleted")]
    ChatsDeleted { rev: u64, person: String, chats: Vec<String> },
    /// A task of `person`'s board, new or changed; only that person is sent it.
    #[serde(rename = "task")]
    Task { rev: u64, person: String, task: Box<Task> },
    #[serde(rename = "task.deleted")]
    TaskDeleted { rev: u64, person: String, id: String },
    /// Messages of `chat` were deleted, or taken back with all that came after them.
    #[serde(rename = "messages.deleted")]
    MessagesDeleted { rev: u64, chat: String, ids: Vec<String> },
    /// The skills bots proposed to `person` changed (one came, or one was answered); only that person is sent it. A
    /// client reads `GET /api/skill-suggestions` again.
    #[serde(rename = "skill_suggestions.changed")]
    SkillSuggestionsChanged { rev: u64, person: String },
    /// The changes suggested to the instructions of a bot changed (one came, or one was answered); only `person`, whose
    /// they are, is sent it. A client reads `GET /api/instruction-suggestions` again.
    #[serde(rename = "instruction_suggestions.changed")]
    InstructionSuggestionsChanged { rev: u64, person: String },
    /// The notes suggested to `person` from their bots' finished work changed; only they are sent it. A client reads
    /// `GET /api/note-suggestions` again.
    #[serde(rename = "note_suggestions.changed")]
    NoteSuggestionsChanged { rev: u64, person: String },
    /// The GitHub repositories on `person`'s board, or how reading them goes, changed; only they are sent it. A client
    /// that shows them reads `GET /api/bots/{bot}/github-repos` again.
    #[serde(rename = "github_repos.changed")]
    GithubReposChanged { rev: u64, person: String },
    /// The cases of `bot`, or how `person`'s last run of them goes, changed; only `person` is sent it. A client that
    /// shows them reads `GET /api/bots/{bot}/cases` again.
    #[serde(rename = "behaviour_cases.changed")]
    BehaviourCasesChanged { rev: u64, person: String, bot: String },
    /// A connection of `person` changed where no request of theirs could hear it, as when a sign-in finishes in the
    /// browser; only that person is sent it. A client that shows the connections reads `GET /api/connections` again.
    #[serde(rename = "connections.changed")]
    ConnectionsChanged { rev: u64, person: String },
    /// The name, profile or picture of `person` changed, on another of their devices as likely as on this one; only
    /// that person is sent it. A client that shows them reads `GET /api/profile` again.
    #[serde(rename = "profile.changed")]
    ProfileChanged { rev: u64, person: String },
    /// Who is on the server changed: someone joined, left, or has another role or name; carries no `rev`, so a client
    /// from before it does not wait for a change it cannot read. A client that shows the people reads `GET /api/people`
    /// again, also on `hello`, as one sent while it was away is not sent again.
    #[serde(rename = "people.changed")]
    PeopleChanged,
    /// What `person` hears of changed, on another of their devices as likely as on this one; carries no `rev`, as
    /// `people.changed`, and only that person is sent it. A client that goes by the choices reads `GET /api/push` again,
    /// also when it connects.
    #[serde(rename = "notice_choices.changed")]
    NoticeChoicesChanged { person: String },
    /// A bot's computer changed: it woke, slept, a person took or gave back its mouse and keyboard, or the bot began
    /// or ended a step on it; carries no `rev`. Only the bot's owner is sent it.
    #[serde(rename = "computer")]
    Computer { state: ComputerState },
    /// How much of a subscription's usage limits is used, newly heard; carries no `rev`. `account` is a Claude
    /// account's id from `GET /api/accounts` (`default` for the server's own sign-in), `antigravity` or `codex` for the
    /// bots' logins, sent to everyone as every bot on it runs against it; or `opencode-go:<person>` for a person's
    /// OpenCode Go key, sent to that person alone. A client that connects is sent the last one of each it may see.
    #[serde(rename = "plan")]
    Plan { account: String, plan: plan::PlanUsage },
    /// The work a chat's bot left running in the background, whole each time it changes and empty once none runs;
    /// carries no `rev`. A client that connects is sent every chat's, after `hello`, which clears what it kept.
    #[serde(rename = "background")]
    Background { chat: String, work: Vec<BackgroundWork> },
    /// The goal a chat's bot goes on toward by itself, whole each time it changes and none once it ended; carries no
    /// `rev`. A client that connects is sent every chat's, after `hello`, which clears what it kept.
    #[serde(rename = "goal")]
    Goal {
        chat: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        goal: Option<ChatGoal>,
    },
    /// The messages people wrote in a chat that its bot has yet to read, whole each time they change and empty once none
    /// waits; carries no `rev`. `other_work` says that the turn they wait behind does work of its own (a routine's run, a
    /// task, another bot's question), which reading one now would cut. A client that connects is sent every chat's,
    /// after `hello`, which clears what it kept. A group chat's are not told.
    #[serde(rename = "waiting")]
    Waiting { chat: String, messages: Vec<WaitingMessage>, other_work: bool },
    /// The file a running turn's call `id` is writing, now and then while the model writes it; carries no `rev` and is
    /// not sent again to a client that connects. `lines` is how many there are so far and `text` the last of them. It
    /// is over when that call ends, another begins or the turn ends.
    #[serde(rename = "writing")]
    Writing { chat: String, turn: String, id: String, path: String, lines: u32, text: String },
    /// The bot of a running turn sums the conversation up to make room, or with `on: false` is done with it; carries no
    /// `rev`. It writes nothing meanwhile, for a minute or two in a long chat, so a client says what it waits for. It is
    /// over as well once the bot writes, thinks or takes a new step, or the turn ends; a step taken before may still end
    /// meanwhile. It is sent again after each snapshot of the turn that comes meanwhile.
    #[serde(rename = "summing_up")]
    SummingUp { chat: String, turn: String, on: bool },
    /// `person` is writing in `chat`, or with `on: false` stopped without sending; carries no `rev`, and the others who
    /// read the chat are sent it. It is sent again every few seconds while they write, so a client shows it for six
    /// seconds after the last one, and no longer once a message of theirs comes: nothing says that an app was closed
    /// half way through a sentence. A client that connects is not told who was writing.
    #[serde(rename = "typing")]
    Typing { chat: String, person: Person, on: bool },
    /// How far `person` has read these chats, on whichever of their devices; only that person is sent it. It carries no
    /// `rev`, so a client from before it does not wait for a change it cannot read. A client that connects is sent all
    /// of theirs, after the changes since it was last there; a time earlier than the one it knows changes nothing.
    #[serde(rename = "chats.read")]
    ChatsRead { person: String, reads: Vec<ChatRead> },
    /// A type this version does not know.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl ServerMsg {
    /// The `rev` of a lasting change; none for live turn events.
    pub fn rev(&self) -> Option<u64> {
        match self {
            ServerMsg::Hello { .. } => None,
            ServerMsg::Message { rev, .. }
            | ServerMsg::Bot { rev, .. }
            | ServerMsg::Group { rev, .. }
            | ServerMsg::GroupDeleted { rev, .. }
            | ServerMsg::Routine { rev, .. }
            | ServerMsg::RoutineDeleted { rev, .. }
            | ServerMsg::BotUnshared { rev, .. }
            | ServerMsg::Card { rev, .. }
            | ServerMsg::Places { rev, .. }
            | ServerMsg::ChatsDeleted { rev, .. }
            | ServerMsg::Task { rev, .. }
            | ServerMsg::TaskDeleted { rev, .. }
            | ServerMsg::MessagesDeleted { rev, .. }
            | ServerMsg::SkillSuggestionsChanged { rev, .. }
            | ServerMsg::InstructionSuggestionsChanged { rev, .. }
            | ServerMsg::BehaviourCasesChanged { rev, .. }
            | ServerMsg::NoteSuggestionsChanged { rev, .. }
            | ServerMsg::GithubReposChanged { rev, .. }
            | ServerMsg::ConnectionsChanged { rev, .. }
            | ServerMsg::ProfileChanged { rev, .. }
            | ServerMsg::Chat { rev, .. } => Some(*rev),
            ServerMsg::TurnStarted { .. }
            | ServerMsg::Delta { .. }
            | ServerMsg::Thought { .. }
            | ServerMsg::Tool { .. }
            | ServerMsg::TurnPlaced { .. }
            | ServerMsg::TurnSnapshot { .. }
            | ServerMsg::PeopleChanged
            | ServerMsg::NoticeChoicesChanged { .. }
            | ServerMsg::Computer { .. }
            | ServerMsg::Plan { .. }
            | ServerMsg::Background { .. }
            | ServerMsg::Goal { .. }
            | ServerMsg::Waiting { .. }
            | ServerMsg::Writing { .. }
            | ServerMsg::SummingUp { .. }
            | ServerMsg::Typing { .. }
            | ServerMsg::ChatsRead { .. }
            | ServerMsg::Unknown => None,
        }
    }
}

/// From a client to the server, over the WebSocket.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum ClientMsg {
    /// The first message after connecting. `since` is the last `rev` the client saw; none on first connect.
    #[serde(rename = "subscribe")]
    Subscribe {
        #[serde(default)]
        since: Option<u64>,
    },
}

/// `GET /api/state`: what a client needs to draw its first screen. Not called `State`, which SwiftUI uses.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerState {
    pub me: Person,
    pub bots: Vec<Bot>,
    #[serde(default)]
    pub groups: Vec<Group>,
    pub chats: Vec<Chat>,
    #[serde(default)]
    pub routines: Vec<Routine>,
    /// Everyone on the server, the person included, for sharing and showing names.
    #[serde(default)]
    pub people: Vec<PersonInfo>,
    /// Where the person keeps bots in their sidebar; a bot not named here is unpinned, after the placed ones.
    #[serde(default)]
    pub places: Vec<BotPlace>,
    pub server_version: String,
}

/// The body of every failed `/api` request.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Unauthorized,
    Forbidden,
    NotFound,
    BadRequest,
    /// The chat already runs a turn and this request needs it idle.
    Busy,
    /// Done already, by this or another device (a card answered twice).
    Conflict,
    /// A code of the person's authenticator app is needed too, and none was given.
    CodeNeeded,
    /// The code given is wrong or was used already.
    CodeRefused,
    Internal,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// The JSON schema of every wire type (draft 2020-12), each type under `$defs`.
pub fn schema() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    generator.subschema_for::<ServerMsg>();
    generator.subschema_for::<ClientMsg>();
    generator.subschema_for::<ServerState>();
    generator.subschema_for::<SecondRules>();
    generator.subschema_for::<PutSecondRules>();
    generator.subschema_for::<SecondAnswer>();
    generator.subschema_for::<SendMessage>();
    generator.subschema_for::<SetChatGoal>();
    generator.subschema_for::<Rewound>();
    generator.subschema_for::<MailSettings>();
    generator.subschema_for::<MailRelay>();
    generator.subschema_for::<SetMailDomain>();
    generator.subschema_for::<MailSecret>();
    generator.subschema_for::<BotMailbox>();
    generator.subschema_for::<ClaimMailName>();
    generator.subschema_for::<BotReview>();
    generator.subschema_for::<ConversationReviews>();
    generator.subschema_for::<AnswerRun>();
    generator.subschema_for::<subscription::Subscription>();
    generator.subschema_for::<subscription::SignIn>();
    generator.subschema_for::<subscription::SignInCode>();
    generator.subschema_for::<today::DeclineRoutineIdea>();
    generator.subschema_for::<whatsapp::WhatsAppRecipients>();
    generator.subschema_for::<ai_account::NewAiAccount>();
    generator.subschema_for::<ai_account::EditAiAccount>();
    generator.subschema_for::<EditComputerSettings>();
    generator.subschema_for::<Sent>();
    generator.subschema_for::<FileInfo>();
    generator.subschema_for::<Skill>();
    generator.subschema_for::<SkillHistory>();
    generator.subschema_for::<RestoreSkill>();
    generator.subschema_for::<Learned>();
    generator.subschema_for::<SkillText>();
    generator.subschema_for::<PutSkill>();
    generator.subschema_for::<NewBotSkill>();
    generator.subschema_for::<GiveNewBots>();
    generator.subschema_for::<SharedSkill>();
    generator.subschema_for::<PutSharedSkill>();
    generator.subschema_for::<SkillSuggestion>();
    generator.subschema_for::<AcceptSkillSuggestion>();
    generator.subschema_for::<InstructionSuggestion>();
    generator.subschema_for::<AcceptInstructionSuggestion>();
    generator.subschema_for::<BehaviourCases>();
    generator.subschema_for::<GithubRepos>();
    generator.subschema_for::<NewGithubRepo>();
    generator.subschema_for::<EditGithubRepo>();
    generator.subschema_for::<GithubWebhook>();
    generator.subschema_for::<RunLessons>();
    generator.subschema_for::<SetRunLessons>();
    generator.subschema_for::<NoteSuggestion>();
    generator.subschema_for::<AcceptNoteSuggestion>();
    generator.subschema_for::<SaveCase>();
    generator.subschema_for::<StartCases>();
    generator.subschema_for::<AnswerCard>();
    generator.subschema_for::<ApiError>();
    generator.subschema_for::<CreateBot>();
    generator.subschema_for::<Created>();
    generator.subschema_for::<DeletedChats>();
    generator.subschema_for::<UpdateBot>();
    generator.subschema_for::<BrowserStatus>();
    generator.subschema_for::<ComputerStatus>();
    generator.subschema_for::<ComputerState>();
    generator.subschema_for::<Library>();
    generator.subschema_for::<LibraryFolderChange>();
    generator.subschema_for::<ComputerControl>();
    generator.subschema_for::<EditGroup>();
    generator.subschema_for::<SetSpaceMembers>();
    generator.subschema_for::<Joined>();
    generator.subschema_for::<AnswerSpaceRequest>();
    generator.subschema_for::<SetPlaces>();
    generator.subschema_for::<EditChat>();
    generator.subschema_for::<Provider>();
    generator.subschema_for::<SetProvider>();
    generator.subschema_for::<ModelList>();
    generator.subschema_for::<AgentInfo>();
    generator.subschema_for::<Note>();
    generator.subschema_for::<Notes>();
    generator.subschema_for::<NewNote>();
    generator.subschema_for::<EditNote>();
    generator.subschema_for::<NoteHistory>();
    generator.subschema_for::<LinkPreview>();
    generator.subschema_for::<NextMessage>();
    generator.subschema_for::<AskKey>();
    generator.subschema_for::<NewAskKey>();
    generator.subschema_for::<MadeAskKey>();
    generator.subschema_for::<AskKeyCalls>();
    generator.subschema_for::<Ask>();
    generator.subschema_for::<Asked>();
    generator.subschema_for::<DoctorReport>();
    generator.subschema_for::<Problems>();
    generator.subschema_for::<ProblemSwitch>();
    generator.subschema_for::<AppCrashes>();
    generator.subschema_for::<ProblemReport>();
    generator.subschema_for::<TurnReport>();
    generator.subschema_for::<DoctorRepair>();
    generator.subschema_for::<PersonRules>();
    generator.subschema_for::<MemoryFlags>();
    generator.subschema_for::<AnswerMemoryFlag>();
    generator.subschema_for::<Promises>();
    generator.subschema_for::<UpcomingRuns>();
    generator.subschema_for::<MemorySettings>();
    generator.subschema_for::<MyProfile>();
    generator.subschema_for::<EditProfile>();
    generator.subschema_for::<ProfilePhoto>();
    generator.subschema_for::<BotPicture>();
    generator.subschema_for::<DrawBotPicture>();
    generator.subschema_for::<EditMemorySettings>();
    generator.subschema_for::<VoiceSettings>();
    generator.subschema_for::<EditVoiceSettings>();
    generator.subschema_for::<CallSays>();
    generator.subschema_for::<CallAsk>();
    generator.subschema_for::<MediaSettings>();
    generator.subschema_for::<EditMediaSettings>();
    generator.subschema_for::<Speak>();
    generator.subschema_for::<TranscribeAvailable>();
    generator.subschema_for::<Transcript>();
    generator.subschema_for::<NewRoutine>();
    generator.subschema_for::<EditRoutine>();
    generator.subschema_for::<RoutineRuns>();
    generator.subschema_for::<RunRoutine>();
    generator.subschema_for::<RoutineHealth>();
    generator.subschema_for::<RoutinesHealth>();
    generator.subschema_for::<FindingAction>();
    generator.subschema_for::<CloseAlert>();
    generator.subschema_for::<PutOffAlert>();
    generator.subschema_for::<RoutineTrials>();
    generator.subschema_for::<StartTrial>();
    generator.subschema_for::<RoutineVersions>();
    generator.subschema_for::<RoutineFeed>();
    generator.subschema_for::<AccessChanges>();
    generator.subschema_for::<FollowUps>();
    generator.subschema_for::<Thread>();
    generator.subschema_for::<Threads>();
    generator.subschema_for::<GroupInfo>();
    generator.subschema_for::<CreateGroupChat>();
    generator.subschema_for::<SetGroupMembers>();
    generator.subschema_for::<SetGroupConnections>();
    generator.subschema_for::<SetGroupBrief>();
    generator.subschema_for::<GroupRoute>();
    generator.subschema_for::<BotTables>();
    generator.subschema_for::<TableRows>();
    generator.subschema_for::<PageApps>();
    generator.subschema_for::<Meeting>();
    generator.subschema_for::<Meetings>();
    generator.subschema_for::<NewMeeting>();
    generator.subschema_for::<MeetingTasks>();
    generator.subschema_for::<Today>();
    generator.subschema_for::<RoutineIdea>();
    generator.subschema_for::<WatchedTool>();
    generator.subschema_for::<Arrival>();
    generator.subschema_for::<UsageReport>();
    generator.subschema_for::<MessageHits>();
    generator.subschema_for::<RowCells>();
    generator.subschema_for::<RowAdded>();
    generator.subschema_for::<ServerSettings>();
    generator.subschema_for::<EditServerSettings>();
    generator.subschema_for::<Limits>();
    generator.subschema_for::<SetLimits>();
    generator.subschema_for::<TelegramLink>();
    generator.subschema_for::<ConnectTelegram>();
    generator.subschema_for::<ChatAppLink>();
    generator.subschema_for::<ConnectChatApp>();
    generator.subschema_for::<Connection>();
    generator.subschema_for::<Connections>();
    generator.subschema_for::<NewConnection>();
    generator.subschema_for::<EditConnection>();
    generator.subschema_for::<SignInUrl>();
    generator.subschema_for::<CodeSignIn>();
    generator.subschema_for::<VaultKey>();
    generator.subschema_for::<VaultKeys>();
    generator.subschema_for::<PushRegister>();
    generator.subschema_for::<PushDevice>();
    generator.subschema_for::<PushDevices>();
    generator.subschema_for::<EditPushDevice>();
    generator.subschema_for::<PushMute>();
    generator.subschema_for::<PushAway>();
    generator.subschema_for::<EditNoticeChoice>();
    generator.subschema_for::<AtComputer>();
    generator.subschema_for::<AtComputerKept>();
    generator.subschema_for::<ActivityStart>();
    generator.subschema_for::<ActivityStarted>();
    generator.subschema_for::<NewVaultKey>();
    generator.subschema_for::<VaultLogin>();
    generator.subschema_for::<VaultLogins>();
    generator.subschema_for::<NewVaultLogin>();
    generator.subschema_for::<VaultAccess>();
    generator.subschema_for::<LimitVault>();
    generator.subschema_for::<GrantVaultItem>();
    generator.subschema_for::<ServerVault>();
    generator.subschema_for::<VaultUses>();
    generator.subschema_for::<BotAdmin>();
    generator.subschema_for::<SetBotAdmin>();
    generator.subschema_for::<Templates>();
    generator.subschema_for::<UseTemplate>();
    generator.subschema_for::<TemplateMade>();
    generator.subschema_for::<ExportTemplate>();
    generator.subschema_for::<LinkedBots>();
    generator.subschema_for::<RoutineEvent>();
    generator.subschema_for::<RoutineEventTaken>();
    generator.subschema_for::<BotVersions>();
    generator.subschema_for::<BotVersionWhole>();
    generator.subschema_for::<RestoreBotVersion>();
    generator.subschema_for::<LinkBot>();
    generator.subschema_for::<MatchBot>();
    generator.subschema_for::<BotChanges>();
    generator.subschema_for::<ExportedTemplate>();
    generator.subschema_for::<DelegationPage>();
    generator.subschema_for::<TaskChecksPage>();
    generator.subschema_for::<TaskCheckRuns>();
    generator.subschema_for::<BotTaskWorktrees>();
    generator.subschema_for::<SetBotTaskWorktrees>();
    generator.subschema_for::<TaskChanges>();
    generator.subschema_for::<MergeTask>();
    generator.subschema_for::<Fallbacks>();
    generator.subschema_for::<BotWebhooks>();
    generator.subschema_for::<SecondFactor>();
    generator.subschema_for::<SecondFactorSetup>();
    generator.subschema_for::<ConfirmSecondFactor>();
    generator.subschema_for::<SecondFactorOn>();
    generator.subschema_for::<RecoveryCodes>();
    generator.subschema_for::<WithCode>();
    generator.subschema_for::<KeyDevice>();
    generator.subschema_for::<AccessKey>();
    generator.subschema_for::<EditBotWebhook>();
    generator.subschema_for::<MadeBotWebhook>();
    generator.subschema_for::<NewBotWebhook>();
    generator.subschema_for::<RenewBotWebhook>();
    generator.subschema_for::<TryBotWebhook>();
    generator.subschema_for::<TriedBotWebhook>();
    generator.subschema_for::<WebhookCalls>();
    generator.subschema_for::<VaultImport>();
    generator.subschema_for::<VaultImportResult>();
    generator.subschema_for::<ContactList>();
    generator.subschema_for::<NewContactDetails>();
    generator.subschema_for::<PaymentCardList>();
    generator.subschema_for::<NewPaymentCard>();
    generator.subschema_for::<ApiDocumentList>();
    generator.subschema_for::<NewApiDocument>();
    generator.subschema_for::<PasswordManagerList>();
    generator.subschema_for::<NewPasswordManager>();
    generator.subschema_for::<DatabaseEncryption>();
    generator.subschema_for::<SetDatabaseEncryption>();
    generator.subschema_for::<LeafbotUpload>();
    generator.subschema_for::<StartLeafbotImport>();
    generator.subschema_for::<LeafbotImport>();
    generator.subschema_for::<TransferPreview>();
    generator.subschema_for::<StartTransferImport>();
    generator.subschema_for::<Catalog>();
    generator.subschema_for::<Tasks>();
    generator.subschema_for::<NewTask>();
    generator.subschema_for::<EditTask>();
    generator.subschema_for::<NewTaskComment>();
    generator.subschema_for::<AddStarter>();
    generator.subschema_for::<account::StartSignIn>();
    generator.subschema_for::<account::FinishSignIn>();
    generator.subschema_for::<account::SignedIn>();
    generator.subschema_for::<account::EditAccount>();
    generator.subschema_for::<account::DeviceSessions>();
    generator.subschema_for::<account::NewServer>();
    generator.subschema_for::<account::AccountServers>();
    generator.subschema_for::<account::LinkToken>();
    generator.subschema_for::<account::Members>();
    generator.subschema_for::<account::EditMember>();
    generator.subschema_for::<account::NewInvite>();
    generator.subschema_for::<account::Invites>();
    generator.subschema_for::<account::HostInvites>();
    generator.subschema_for::<account::HostInviteMade>();
    generator.subschema_for::<account::Ticket>();
    generator.subschema_for::<account::PairCode>();
    generator.subschema_for::<PairDevice>();
    generator.subschema_for::<TicketDevice>();
    generator.subschema_for::<DeviceToken>();
    generator.subschema_for::<ServerSessions>();
    generator.subschema_for::<LinkAccount>();
    generator.subschema_for::<LinkStatus>();
    generator.subschema_for::<BotShares>();
    generator.subschema_for::<InviteGuest>();
    generator.subschema_for::<SetTogether>();
    generator.subschema_for::<SetTyping>();
    generator.subschema_for::<ReadChat>();
    generator.subschema_for::<WhatsAppStatus>();
    generator.subschema_for::<LinkWhatsApp>();
    generator.subschema_for::<WhatsAppLinks>();
    generator.subschema_for::<UpdateWhatsApp>();
    generator.subschema_for::<WhatsAppChats>();
    generator.subschema_for::<SetWhatsAppChat>();
    generator.subschema_for::<WhatsAppDrafts>();
    generator.subschema_for::<computer::BrowserSays>();
    generator.subschema_for::<computer::BrowserAsk>();
    let defs = generator.take_definitions(true);
    serde_json::json!({ "$schema": "https://json-schema.org/draft/2020-12/schema", "$defs": defs })
}

// Each module's types are re-exported here, so every type is `protocol::Name` whichever file holds it, and the schema
// and the generated Swift name them the same.
mod secrets;
mod chat;
mod goal;
mod sessions;
mod bots;
mod bot_tools;
mod engines;
mod memory;
mod skills;
mod cards;
mod doctor;
mod problems;
mod ask;
mod profile;
mod media;
mod local;
mod routines;
mod routine_triggers;
mod routine_trials;
mod routine_runs;
mod reviews;
mod second_yes;
mod proactive;
mod follow_ups;
mod threads;
mod meetings;
mod tables;
mod page_apps;
mod tasks;
mod catalog;
mod usage;
mod mail;
mod server_settings;
mod chat_apps;
mod connections;
mod vault;
mod leafbot_import;
mod transfer_import;
mod push;
pub use chat::*;
pub use goal::*;
pub use sessions::*;
pub use bots::*;
pub use bot_tools::*;
pub use engines::*;
pub use memory::*;
pub use skills::*;
pub use cards::*;
pub use doctor::*;
pub use problems::*;
pub use ask::*;
pub use profile::*;
pub use media::*;
pub use local::*;
pub use routines::*;
pub use routine_triggers::*;
pub use routine_trials::*;
pub use routine_runs::*;
pub use reviews::*;
pub use second_yes::*;
pub use follow_ups::*;
pub use threads::*;
pub use meetings::*;
pub use tables::*;
pub use page_apps::*;
pub use tasks::*;
pub use catalog::*;
pub use usage::*;
pub use mail::*;
pub use server_settings::*;
pub use chat_apps::*;
pub use connections::*;
pub use vault::*;
pub use leafbot_import::*;
pub use transfer_import::*;
pub use push::*;
pub mod account;
pub mod ai_account;
pub mod computer;
pub mod contacts;
pub mod payment;
pub mod api_docs;
pub mod password_managers;
pub mod database;
mod behaviour_cases;
mod instruction_suggestions;
mod run_lessons;
mod github_issues;
pub mod items;
pub mod kotlin;
mod card_words;
pub mod library;
pub mod today;
pub mod turn_parts;
pub mod models;
pub mod notes;
pub mod plan;
pub mod quiet;
pub mod hook_apps;
pub mod routine_parts;
pub mod spaces;
pub mod subscription;
pub mod swift;
mod bot_webhooks;
pub mod caller_place;
mod second_factor;
mod bot_admin;
mod templates;
mod bot_links;
mod bot_versions;
mod routine_events;
mod delegation;
mod task_checks;
mod task_worktrees;
mod fallbacks;
mod vault_access;
pub mod vault_import;
pub mod voice;
pub mod whatsapp;

pub use today::{Arrival, CloseAlert, DeclineRoutineIdea, LooseEnd, LooseEndKind, PutOffAlert, RoutineAlert, RoutineIdea, Today};
pub use ai_account::{AiAccount, DEFAULT_ACCOUNT, EditAiAccount, NewAiAccount};
pub use contacts::{ContactDetails, ContactList, ContactParts, NewContactDetails};
pub use database::{DATABASE_CONVERTING_FILE, DatabaseEncryption, SetDatabaseEncryption};
pub use password_managers::{NewPasswordManager, PasswordManager, PasswordManagerKind, PasswordManagerList, PasswordManagerProblem};
pub use api_docs::{ApiDocument, ApiDocumentList, NewApiDocument};
pub use payment::{CardBrand, CardProblem, CardProblemReason, NewPaymentCard, PaymentCard, PaymentCardList};
pub use computer::{ComputerControl, ComputerPhase, ComputerState};
pub use hook_apps::{HOOK_APPS, HookApp, HookEvent, HookSign, hook_app_filter, hook_app_of};
pub use routine_parts::{CheckKind, FindingAction, HealthFinding, NumberRule, RoutineAttention, RoutineCheck, RoutinesHealth, VersionStats, WaitOn};
pub use behaviour_cases::{
    BehaviourCase, BehaviourCases, CaseEvidence, CaseExpect, CaseKind, CaseProblem, CaseProblemKind, CaseResult, CaseRun, CaseRunStatus, CaseStatus, CaseTarget, SaveCase, StartCases,
};
pub use github_issues::{EditGithubRepo, GithubAccount, GithubRepo, GithubRepos, GithubWebhook, IssueReport, NewGithubRepo, PullState, TaskIssue, TaskPull};
pub use run_lessons::{AcceptNoteSuggestion, LessonsEvery, NoteSuggestion, RunLessons, SetRunLessons, WorkKind, WorkSource};
pub use instruction_suggestions::{AcceptInstructionSuggestion, InstructionSuggestion, SuggestionTrigger};
pub use items::{CardItem, ItemsLayout, ItemsTotal};
pub use card_words::written_number;
pub mod proof;
pub mod pictures;
pub use pictures::{BotPicture, DrawBotPicture, ProfilePhoto};
pub use proof::{ProofCheck, ProofGoal, ProofItem, ProofKind};
pub use voice::{CALL_RATE, CallAsk, CallEnd, CallSays, EditVoiceSettings, LIVE_PROVIDERS, VoiceSettings, call_path};
pub use models::{EFFORTS, ModelChoice, ModelList};
pub use proactive::{PROACTIVE_TURNS, ProactiveDay, ProactiveKind, ProactiveTurn, Proactivity};
pub use notes::{EditMemorySettings, EditNote, MemorySettings, NewNote, Note, NoteChange, NoteHistory, NoteSource, Notes};
pub use library::{LIBRARY_FOLDER_LEVELS, LIBRARY_FOLDER_NAME_MAX, LIBRARY_FOLDERS_MAX, Library, LibraryFolder, LibraryFolderChange, LibraryItem, LibraryKind};
pub use second_factor::{AccessKey, ConfirmSecondFactor, KeyDevice, RecoveryCodes, SecondFactor, SecondFactorOn, SecondFactorSetup, WithCode};
pub use bot_webhooks::{BotWebhook, BotWebhooks, EditBotWebhook, MadeBotWebhook, NewBotWebhook, RenewBotWebhook, TriedBotWebhook, TryBotWebhook, WebhookCall, WebhookCalls, WebhookOutcome};
pub use fallbacks::{FALLBACKS_MAX, FallbackTarget, Fallbacks};
pub use bot_admin::{ADMIN_DAYS, AdminRight, BotAdmin, SetBotAdmin};
pub use bot_links::{BotChange, BotChanges, BotPart, LinkBot, LinkedBot, LinkedBots, MatchBot};
pub use routine_events::{EventOutcome, RoutineEvent, RoutineEventTaken};
pub use bot_versions::{BotVersion, BotVersionContent, BotVersionWhole, BotVersions, RestoreBotVersion};
pub use templates::{ExportTemplate, ExportedTemplate, TEMPLATE_VERSION, TeamTemplate, TemplateAgent, TemplateAnswer, TemplateDelegate, TemplateEntry, TemplateGates, TemplateHandover, TemplateMade, TemplateParam, TemplateRoutine, TemplateRoutineSettings, TemplateSkill, TemplateTask, Templates, UseTemplate};
pub use task_checks::{CheckResult, CheckState, CheckedBy, TaskCheck, TaskCheckRun, TaskCheckRuns, TaskChecks, TaskChecksPage};
pub use task_worktrees::{BotTaskWorktrees, ChangedFile, MergeTask, SetBotTaskWorktrees, TaskChanges, TaskWorktree, WorktreeState};
pub use delegation::{DelegateTo, DelegateWay, Delegation, DelegationPage, EscalateOn, Escalation, LabelledBot};
pub use vault_access::{GrantVaultItem, LimitVault, ServerVault, ServerVaultBot, VaultAccess, VaultAccessItem, VaultKind, VaultUse, VaultUses};
pub use vault_import::{VaultImport, VaultImportAdd, VaultImportReason, VaultImportResult, VaultImportSkip};
pub use whatsapp::{
    LinkWhatsApp, SetWhatsAppChat, UpdateWhatsApp, WHATSAPP_RECIPIENTS_MAX, WhatsAppChat, WhatsAppChats, WhatsAppDraft, WhatsAppDraftState, WhatsAppDrafts,
    WhatsAppLinks, WhatsAppReads, WhatsAppRecipients, WhatsAppRule, WhatsAppState, WhatsAppStatus,
};
pub use spaces::{AnswerSpaceRequest, JoinState, Joined, SetSpaceMembers, SpaceKind};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_types_are_read_not_rejected() {
        let msg: ServerMsg = serde_json::from_str(r#"{"type":"reaction.added","rev":9}"#).unwrap();
        assert_eq!(msg, ServerMsg::Unknown);
        let part: Part = serde_json::from_str(r#"{"kind":"image","hash":"x"}"#).unwrap();
        assert_eq!(part, Part::Unknown);
        let status: MessageStatus = serde_json::from_str(r#""queued""#).unwrap();
        assert_eq!(status, MessageStatus::Unknown);
        // What the desktop app reads over HTTP keeps reading too.
        let check: DoctorCheck = serde_json::from_str(r#"{"id":"disk","status":"info","count":0,"repairable":false}"#).unwrap();
        assert_eq!(check.status, DoctorStatus::Unknown);
        assert_eq!(serde_json::from_str::<ProfileFocus>(r#""hobby""#).unwrap(), ProfileFocus::Unknown);
        assert_eq!(serde_json::from_str::<PushLevel>(r#""quiet""#).unwrap(), PushLevel::Unknown);
    }

    #[test]
    fn message_round_trips_with_camel_case_fields() {
        let msg = ServerMsg::Message {
            rev: 3,
            message: ChatMessage {
                id: "m1".into(),
                chat: "c1".into(),
                author: Author::Person { id: "p1".into(), name: "Ada".into() },
                parts: vec![Part::Text { text: "İyi günler, ışık".into() }],
                created_at: 1,
                turn: None,
                client_nonce: Some("n1".into()),
                status: MessageStatus::Done,
                error: None,
                reaction: None,
                reply_to: None,
                event: None,
            },
            about: None,
            hushed: false,
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains(r#""clientNonce":"n1""#), "{json}");
        assert!(json.contains(r#""createdAt":1"#), "{json}");
        assert!(!json.contains("error"), "{json}");
        assert_eq!(serde_json::from_str::<ServerMsg>(&json).unwrap(), msg);
    }

    #[test]
    fn schema_leaves_out_the_unknown_variants() {
        let text = schema().to_string();
        assert!(!text.contains("\"Unknown\""), "Unknown leaked into the schema");
        assert!(text.contains("turn.snapshot"));
    }

    /// The iPhone app's tests read the same sample feed.
    #[test]
    fn the_shared_sample_feed_reads_back_unchanged() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let feed = std::fs::read_to_string(root.join("apps/ios/OrbKit/Tests/OrbKitTests/events.jsonl")).unwrap();
        for line in feed.lines() {
            let msg: ServerMsg = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
            assert_ne!(msg, ServerMsg::Unknown, "{line}");
            let again: serde_json::Value = serde_json::to_value(&msg).unwrap();
            let original: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(again, original, "the server would write this line differently");
        }
    }

    #[test]
    fn generated_files_are_up_to_date() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let schema = schema();
        let on_disk = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_default();
        let hint = "run `cargo run -p protocol --bin gen`";
        assert_eq!(on_disk("crates/protocol/schema.json"), serde_json::to_string_pretty(&schema).unwrap() + "\n", "{hint}");
        assert_eq!(on_disk("apps/ios/OrbKit/Sources/OrbKit/Protocol.swift"), swift::swift(&schema).expect("schema fits the generator"), "{hint}");
        assert_eq!(on_disk("apps/android/kit/src/main/kotlin/com/openrustbot/kit/Protocol.kt"), kotlin::kotlin(&schema).expect("schema fits the generator"), "{hint}");
    }
}

