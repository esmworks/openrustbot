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
    /// A saved message, new or changed.
    #[serde(rename = "message")]
    Message { rev: u64, message: ChatMessage },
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
    /// A connection of `person` changed where no request of theirs could hear it, as when a sign-in finishes in the
    /// browser; only that person is sent it. A client that shows the connections reads `GET /api/connections` again.
    #[serde(rename = "connections.changed")]
    ConnectionsChanged { rev: u64, person: String },
    /// The name, profile or picture of `person` changed, on another of their devices as likely as on this one; only
    /// that person is sent it. A client that shows them reads `GET /api/profile` again.
    #[serde(rename = "profile.changed")]
    ProfileChanged { rev: u64, person: String },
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
            | ServerMsg::ConnectionsChanged { rev, .. }
            | ServerMsg::ProfileChanged { rev, .. }
            | ServerMsg::Chat { rev, .. } => Some(*rev),
            ServerMsg::TurnStarted { .. }
            | ServerMsg::Delta { .. }
            | ServerMsg::Thought { .. }
            | ServerMsg::Tool { .. }
            | ServerMsg::TurnSnapshot { .. }
            | ServerMsg::Computer { .. }
            | ServerMsg::Plan { .. }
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

/// A message of a chat, as saved.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub chat: String,
    pub author: Author,
    /// Text and tool calls in the order they were written. A person's message has one text part.
    pub parts: Vec<Part>,
    /// Unix milliseconds.
    pub created_at: i64,
    /// The turn that wrote a bot message; none for a person's message.
    #[serde(default)]
    pub turn: Option<String>,
    /// The id the sending client gave a person's message, so it can match its own pending copy.
    #[serde(default)]
    pub client_nonce: Option<String>,
    pub status: MessageStatus,
    /// Why a turn failed, in words for a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The emoji the other side put on the message: the chat's person on a bot's message, the bot on the person's;
    /// none when nobody reacted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reaction: Option<String>,
    /// The bot's message a person's message answers, as it read when they answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<Quoted>,
    /// What happened in the chat, for a message that tells of it rather than says something: a client draws it as a
    /// line between the messages. Its text parts say the same in words, for a client that does not know the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<ChatEvent>,
}

/// Something that happened in a chat, which a client shows as a line between the messages.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ChatEvent {
    /// A run of a routine started here; the message holds the run's instructions and is the person's, since the
    /// person set the routine up. The run's answer is the bot message after it.
    RoutineRun { routine: String, run: String, name: String },
    /// The chat's bot made, changed or deleted one of its routines.
    Routine { routine: String, name: String, change: RoutineChange },
    /// The chat's bot wrote to another bot (`sent`), or another bot wrote to it or answered it. `chat` is where the two
    /// bots talk, which the person may read.
    BotMessage { bot: String, chat: String, sent: bool },
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RoutineChange {
    Created,
    Updated,
    Deleted,
    /// It turned itself off after failing too many times in a row.
    Stopped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Another message named by this one: its id and the start of its words.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Quoted {
    pub id: String,
    pub text: String,
}

/// Who wrote a message.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind")]
pub enum Author {
    #[serde(rename = "person")]
    Person { id: String, name: String },
    #[serde(rename = "bot")]
    Bot { id: String, name: String },
    /// The server itself, in a group chat: it says why bots stopped handing work to each other.
    #[serde(rename = "system")]
    System,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A part of a message or of a running turn.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind")]
pub enum Part {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "tool")]
    Tool {
        id: String,
        name: String,
        status: ToolStatus,
        /// What the bot said it does with the call, in its own words, when it said so.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Why the call failed, in its tool's words and shortened, when it failed and the tool said why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// What the bot thought before it went on, kept apart from its answer: other bots and search read only the
    /// `text` parts. Times are milliseconds since the epoch; `endedAt` is missing while the bot still writes it.
    #[serde(rename = "thought")]
    Thought {
        text: String,
        #[serde(rename = "startedAt")]
        started_at: i64,
        #[serde(rename = "endedAt", default, skip_serializing_if = "Option::is_none")]
        ended_at: Option<i64>,
    },
    /// A file sent with the message; `GET /api/files/{id}` gives it.
    #[serde(rename = "file")]
    File { id: String, name: String, mime: String, size: u64 },
    /// Where a card of the turn shows; the `card` event carries it.
    #[serde(rename = "card")]
    Card { id: String },
    /// Short answers the bot offers under its reply (`quick_replies`): while its message is the chat's last, each is
    /// a button that sends those words as the person's next message.
    #[serde(rename = "replies")]
    Replies { options: Vec<String> },
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ToolStatus {
    Running,
    Completed,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// How the turn that wrote a message ended. A person's message is always `done`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MessageStatus {
    Done,
    /// A person stopped the turn.
    Stopped,
    /// The server stopped while the turn ran. The client offers "Continue"; the server never restarts the
    /// turn by itself, because a half-run command may have had side effects.
    Interrupted,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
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

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// Someone who uses this server, as the others see them (`GET /api/people`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersonInfo {
    pub id: String,
    pub name: String,
    pub role: account::Role,
    /// Whether the person signs in with an account. Someone brought from a backup of the earlier app has none until
    /// they accept an invite made for them; none from a server too old to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked: Option<bool>,
}

/// `POST /api/sessions/pair`: a device trades the code from the QR code for a session of its own.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairDevice {
    pub code: String,
    pub device: String,
}

/// `POST /api/sessions/ticket`: a device trades a ticket from the account service for a session of its own.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TicketDevice {
    pub ticket: String,
    pub device: String,
}

/// The key a device uses from then on, as `Authorization: Bearer <token>`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceToken {
    pub token: String,
    pub session: String,
    pub me: Person,
    /// Unix ms after which the device needs a new ticket; none for a device paired with a code.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

/// A device with a session on this server (`GET /api/sessions`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerSession {
    pub id: String,
    pub device: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// The session this request came with.
    pub current: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerSessions {
    pub sessions: Vec<ServerSession>,
}

/// `POST /api/link`: the owner links the server to an account service with the token it gave.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkAccount {
    /// The account service, like `https://account.example.com`. Empty with an install code: openrustbot.com's.
    #[serde(default)]
    pub service: String,
    /// A link token from the server's own account service, or an install code from openrustbot.com.
    pub token: String,
}

/// `GET /api/link`: whether the server is linked, and how its member list stands.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkStatus {
    pub linked: bool,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub server: Option<String>,
    /// The address phones are given; the server tells the account service.
    #[serde(default)]
    pub url: Option<String>,
    /// Unix ms of the last member list read from the account service.
    #[serde(default)]
    pub checked_at: Option<i64>,
    /// Why the last read failed, when it did.
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// The sidebar group; none for an ungrouped bot. Its owner's folder is told to the owner only; a team space, to
    /// everyone who sees the bot.
    #[serde(default)]
    pub group: Option<String>,
    /// An emoji or short text drawn as the bot's avatar.
    #[serde(default)]
    pub avatar: Option<String>,
    /// The colour under its avatar, `#rrggbb`; without one, clients pick one from its id.
    #[serde(default)]
    pub color: Option<String>,
    /// A line saying what the bot does.
    #[serde(default)]
    pub description: Option<String>,
    /// Added to the agent's system prompt.
    #[serde(default)]
    pub instructions: Option<String>,
    /// The model; the engine's default when none.
    #[serde(default)]
    pub model: Option<String>,
    /// How hard the model thinks, one of [`EFFORTS`]; the model's own default when none.
    #[serde(default)]
    pub effort: Option<String>,
    /// `claude`, `codezal`, `codex` or `script`.
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
    /// A manager reads the chats of its person's other bots.
    #[serde(default)]
    pub manager: Option<bool>,
    /// The manager bot it reports to, which answers the questions it asks its person; none when it reports to no one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports_to: Option<String>,
    /// A second model that looks at a step waiting on the person's yes: `claude` for Claude's small model; none
    /// for no reviewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    /// Paused by its owner: it starts no turn and runs no routine until resumed.
    #[serde(default)]
    pub paused: Option<bool>,
    /// The bot has a browser of its own to open pages with, driven by the server.
    #[serde(default)]
    pub browser: Option<bool>,
    /// The bot has a computer of its own to run commands in, a container the server keeps for it.
    #[serde(default)]
    pub computer: Option<bool>,
    /// The image its computer is made from, when the owner chose one other than the server's default.
    #[serde(default)]
    pub computer_image: Option<String>,
    /// The folder on the server's computer the bot works in, in its owner's own chats; its own folder when none. Given
    /// only to the owner.
    #[serde(default)]
    pub project_dir: Option<String>,
    /// Folders it reads but changes nothing in, though they lie in a folder it writes in (full paths). Given only to
    /// the owner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked_dirs: Vec<String>,
    /// Whether its agent stays in its folders in its owner's own chats too. Without it a bot with full access reaches
    /// the whole computer there, as its owner's own tool; in other people's chats it always stays in its folders.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder_only: bool,
    /// The voice its replies are read aloud in, as the reading device names it (macOS `say -v`); none, or one the
    /// device does not have, reads in the device's voice for the app's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    /// The document its instructions come from; none when they are written on its page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions_doc: Option<InstructionsDoc>,
    /// `ask` when the bot asks its person before a step (an approval card); none when it has full access.
    #[serde(default)]
    pub approval: Option<String>,
    /// What the bot does without asking in `ask` mode: tool names, and `Bash(command words)` for a command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow_rules: Vec<String>,
    /// What the bot always asks about in `ask` mode, even when an allow rule is broader; it wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ask_rules: Vec<String>,
    /// What the bot is never let do in `ask` mode: refused without a card, before the other two lists are read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub block_rules: Vec<String>,
    /// The server-wide AI account a Claude bot runs on (an id from `GET /api/accounts`); none for the server's own
    /// sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Accounts it moves to, in this order, when its own hits a limit; at most five. `default` names the server's
    /// own sign-in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backup_accounts: Vec<String>,
    /// Where its browser keeps its sign-ins: [`OWN_BROWSER_PROFILE`] for a profile of its own, the id of one of its
    /// owner's [`BrowserProfile`]s, or none for the owner's shared profile, which their other bots on it share.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_profile: Option<String>,
    /// The person whose bot it is; someone else's for a bot shared with the person.
    #[serde(default)]
    pub owner: Option<String>,
    /// Who else may use it, besides the owner.
    #[serde(default)]
    pub shares: Vec<BotShare>,
}

/// A document at an address that a bot's instructions come from. The server reads it once a day; text that differs
/// from the instructions waits for a yes before the bot follows it, so a change made at the address does not reach
/// the bot unseen.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstructionsDoc {
    pub url: String,
    /// When it was last read, Unix milliseconds; none before the first reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    /// Why the last reading failed, in English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The document's text when it differs from the instructions and was neither taken nor turned down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<String>,
}

/// `POST /api/bots/{bot}/instructions/accept`: takes the document's waiting text as the instructions. `expected` is
/// the text the person saw; one that changed since is not taken.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInstructions {
    pub expected: String,
}

/// What a person a bot is shared with may do with it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ShareLevel {
    /// Talk with it in chats of their own.
    Talk,
    /// Also change its name, avatar, instructions and model.
    Edit,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl ShareLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            ShareLevel::Talk => "talk",
            ShareLevel::Edit => "edit",
            ShareLevel::Unknown => "unknown",
        }
    }

    /// The more of two.
    pub fn max_level(self, other: ShareLevel) -> ShareLevel {
        if self == ShareLevel::Edit || other == ShareLevel::Edit { ShareLevel::Edit } else { self }
    }

    pub fn parse(text: &str) -> ShareLevel {
        match text {
            "talk" => ShareLevel::Talk,
            "edit" => ShareLevel::Edit,
            _ => ShareLevel::Unknown,
        }
    }
}

/// One person a bot is shared with, or everyone on the server when `person` is none.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotShare {
    #[serde(default)]
    pub person: Option<String>,
    pub level: ShareLevel,
}

/// `PUT /api/bots/{bot}/shares`: everyone the bot is shared with, replacing the list.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotShares {
    pub shares: Vec<BotShare>,
}

/// Where one person keeps a bot in their sidebar: pinned among the large faces at the top or not, and its order
/// there or in its section. It is that person's alone; the bot's group is its owner's and is on the bot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotPlace {
    pub bot: String,
    #[serde(default)]
    pub pinned: bool,
    /// Bots are listed by this, smallest first.
    #[serde(default)]
    pub position: i64,
}

/// `PUT /api/places`: the places to keep for the person; bots not named keep theirs.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct SetPlaces {
    pub places: Vec<BotPlace>,
}

/// A group of bots in the sidebar: one person's folder, or with `kind` a team space (see [`spaces`]).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Groups are listed by this, smallest first.
    pub position: i64,
    /// Set on a team space: who sees it and how one gets in. None on a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<SpaceKind>,
    /// A space whose members may also change its bots, not only talk with them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members_edit: Option<bool>,
    /// A space's members, in the order they came in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// Those who asked to join a closed space. The owner and the admins see them all, anyone else only themselves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<String>,
}

/// `POST /api/bots`. The server makes the bot's first chat with it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CreateBot {
    pub name: String,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub engine: Option<String>,
    /// The bot sets itself up: its first turn starts at once, greets the person and asks what it is for, and it
    /// writes its own description and instructions from the answers. Only for a bot made without instructions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub set_up: bool,
}

/// Answer to `CreateBot`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Created {
    pub bot: Bot,
    pub chat: Chat,
}

/// `PATCH /api/bots/{bot}`: only the fields given change. An empty string clears `group`, `avatar`, `color`,
/// `description`, `instructions` and `model`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBot {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// `claude`, `codezal` or `codex`; given with `model` when the bot moves to a model the other engine runs. The bot's
    /// chats then start new sessions, since one engine cannot resume the other's.
    #[serde(default)]
    pub engine: Option<String>,
    /// One of [`EFFORTS`], or empty to leave it to the model.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub archived: Option<bool>,
    #[serde(default)]
    pub manager: Option<bool>,
    /// The manager bot it reports to, one of the owner's; empty for none. The owner's alone.
    #[serde(default)]
    pub reports_to: Option<String>,
    /// The reviewer, `claude` or empty for none. The owner's alone.
    #[serde(default)]
    pub reviewer: Option<String>,
    /// Pauses (true) or resumes (false) the bot.
    #[serde(default)]
    pub paused: Option<bool>,
    /// Gives the bot a browser (true) or takes it away (false); the owner's alone.
    #[serde(default)]
    pub browser: Option<bool>,
    /// Gives the bot a computer (true) or takes it away (false); the owner's alone.
    #[serde(default)]
    pub computer: Option<bool>,
    /// The image its computer is made from; empty for the server's default. The owner's alone.
    #[serde(default)]
    pub computer_image: Option<String>,
    /// The folder the bot works in, as a full path; empty for its own. The owner's alone, and only one who runs or
    /// administers the server sets it.
    #[serde(default)]
    pub project_dir: Option<String>,
    /// Folders it reads but changes nothing in, as full paths; the whole list, empty for none. The owner's alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked_dirs: Option<Vec<String>>,
    /// Whether its agent stays in its folders in its owner's own chats too. The owner's alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_only: Option<bool>,
    /// The voice its replies are read aloud in; empty for the device's own. Anyone who may edit the bot.
    #[serde(default)]
    pub voice: Option<String>,
    /// The address of a document its instructions come from (https); empty to write them on its page again. While
    /// one is given, the instructions are not changed otherwise.
    #[serde(default)]
    pub instructions_url: Option<String>,
    /// `full` (the default) or `ask`: whether a step the agent wants leave for waits for its person's answer on a
    /// card. The owner's alone.
    #[serde(default)]
    pub approval: Option<String>,
    /// Replaces the bot's allow rules. The owner's alone.
    #[serde(default)]
    pub allow_rules: Option<Vec<String>>,
    /// Replaces the bot's always-ask rules. The owner's alone.
    #[serde(default)]
    pub ask_rules: Option<Vec<String>>,
    /// Replaces the bot's block rules. The owner's alone.
    #[serde(default)]
    pub block_rules: Option<Vec<String>>,
    /// The account a Claude bot runs on; empty for the server's own sign-in. The owner's alone.
    #[serde(default)]
    pub account: Option<String>,
    /// Replaces the accounts the bot moves to when its own hits a limit (five at most). The owner's alone.
    #[serde(default)]
    pub backup_accounts: Option<Vec<String>>,
    /// Moves the bot's browser to another profile: [`SHARED_BROWSER_PROFILE`], [`OWN_BROWSER_PROFILE`] or one of the
    /// owner's profiles by id. Its browser closes, so no page keeps the sign-ins of the profile it left. The owner's
    /// alone.
    #[serde(default)]
    pub browser_profile: Option<String>,
}

/// A bot's browser on its owner's shared profile, as [`UpdateBot::browser_profile`] says it.
pub const SHARED_BROWSER_PROFILE: &str = "shared";
/// A bot's browser on a profile of its own, which no other bot shares.
pub const OWN_BROWSER_PROFILE: &str = "own";
/// The longest name of a browser profile.
pub const BROWSER_PROFILE_NAME_MAX: usize = 60;

/// One of a person's browser profiles: a set of sign-ins the bots on it share. The browser of each bot keeps its own
/// pages; their sign-in cookies are what is shared.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BrowserProfile {
    pub id: String,
    pub name: String,
}

/// `POST /api/browser-profiles` makes one; `PATCH /api/browser-profiles/{id}` renames it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NameBrowserProfile {
    pub name: String,
}

/// `GET /api/browser`: whether this server can run the browsers bots are given, and which program it would use.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStatus {
    pub available: bool,
    /// The program that would run, when there is one.
    #[serde(default)]
    pub binary: Option<String>,
    /// Why there is none, in the language asked for.
    #[serde(default)]
    pub reason: Option<String>,
}

/// `GET /api/computer`: whether this server can run the computers bots are given, and which Docker it would use.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComputerStatus {
    pub available: bool,
    /// The Docker program that would run, when one was found.
    #[serde(default)]
    pub binary: Option<String>,
    /// Why computers cannot run, in the language asked for.
    #[serde(default)]
    pub reason: Option<String>,
    /// The image a computer is made from unless its bot's owner chose another.
    pub default_image: String,
    /// After how many minutes nobody used it a computer is put to sleep, on the desktop app's own server, where it
    /// can be changed (`PATCH /api/computer`); none on a server elsewhere, where it is fixed.
    #[serde(default)]
    pub sleep_minutes: Option<u32>,
}

/// The fewest and the most minutes `sleep_minutes` takes, and what it is until it is changed.
pub const COMPUTER_SLEEP_MIN: u32 = 5;
pub const COMPUTER_SLEEP_MAX: u32 = 1440;
pub const COMPUTER_SLEEP_DEFAULT: u32 = 10;

/// `PATCH /api/computer`
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditComputerSettings {
    pub sleep_minutes: u32,
}

/// `POST /api/groups` and `PATCH /api/groups/{group}`. A `kind` on a new group makes a team space, which only the
/// owner and the admins make and change; a `kind` on one's own folder turns it into a space, its bots with it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditGroup {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub kind: Option<SpaceKind>,
    #[serde(default)]
    pub members_edit: Option<bool>,
}

/// `POST /api/bots/{bot}/chats` and `PATCH /api/chats/{chat}`. A new chat takes only `title`; a change sets what it
/// names and leaves the rest. Only `title` applies to a group chat.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditChat {
    #[serde(default)]
    pub title: Option<String>,
    /// One emoji; empty takes the icon away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    /// Puts the chat out of the list until this time, in milliseconds since the epoch; 0 brings it back now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<i64>,
}

/// A promise the person made to someone else, kept by a bot (`GET /api/promises`, and on Today).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Promise {
    pub id: String,
    pub bot: String,
    /// The chat it was kept from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    pub what: String,
    pub to: String,
    /// The day it is due, YYYY-MM-DD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Promises {
    pub promises: Vec<Promise>,
}

/// A gap a bot left in its notes (`GET /api/memory-flags`): something it needed during a task and could not find, or
/// a note it saw contradicted.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFlag {
    pub id: String,
    pub bot: String,
    pub bot_name: String,
    /// The chat it came up in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// `missing` or `wrong`.
    pub kind: String,
    pub about: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    /// The note that may be wrong, and its words now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note_text: Option<String>,
    /// A page where the answer may be found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// How many times it came up.
    pub times: u32,
    pub last_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryFlags {
    pub flags: Vec<MemoryFlag>,
}

/// `POST /api/memory-flags/{id}/answer`: the right information, which becomes a note.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AnswerMemoryFlag {
    pub text: String,
}

/// `GET`/`PUT /api/rules`: rules a person writes once for all the bots they own, read before each bot's own lists
/// and written the same way.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PersonRules {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub ask: Vec<String>,
    #[serde(default)]
    pub block: Vec<String>,
}

/// How a check of the server's own data came out.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum DoctorStatus {
    #[default]
    Ok,
    Warn,
    Bad,
}

/// One check of `GET /api/doctor`: `stuck_turns`, `stale_cards`, `stray_folders`, `database` or `disk`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub id: String,
    pub status: DoctorStatus,
    /// How many were found.
    pub count: u64,
    /// For the folders, their size; for the disk, its free space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Whether `POST /api/doctor/repair` can mend what was found.
    pub repairable: bool,
}

/// `GET /api/doctor`, for a manager: the server's check of its own data.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
    /// Where a repair moved the folders left behind, in the data folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
}

/// `POST /api/doctor/repair`: the checks to repair, by id.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorRepair {
    pub checks: Vec<String>,
}

/// `GET /api/notes/history`: a change to one of the person's notes, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteChange {
    pub id: String,
    pub note: String,
    /// The bot whose notes it is in; none for the person's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    /// `write`, `update` or `forget`.
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// `person`, `bot`, `review` (a bot going over a chat) or `tidy` (the weekly tidy-up).
    pub by: String,
    pub at: i64,
    /// Whether `POST /api/notes/history/{id}/restore` can take it back now: nothing changed the note since.
    pub restorable: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteHistory {
    pub changes: Vec<NoteChange>,
}

/// The message the person is likely to send next (`POST /api/chats/{chat}/next`); none when no next one is clear.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NextMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// What a link leads to, read by the server from the page's head when the person asks (`GET /api/link-preview?url=`):
/// the page's own words about itself, plain text. Any part may be missing.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreview {
    /// The address read, after any redirect it was sent on by.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The site's name, as it gives it, or else its host.
    pub site: String,
}

/// A key a person made to ask their bots from a script (`POST /api/ask/{bot}`), as `GET /api/ask-keys` lists it. The
/// key itself is shown once, when it is made.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AskKey {
    pub id: String,
    /// What the person called it: the script or machine it is for.
    pub name: String,
    /// Unix milliseconds.
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

/// `POST /api/ask-keys`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewAskKey {
    pub name: String,
}

/// A key just made: the only time its secret is given.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MadeAskKey {
    pub key: AskKey,
    /// What a script sends as `Authorization: Bearer`.
    pub secret: String,
}

/// `POST /api/ask/{bot}`: words for the bot, from a script.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub text: String,
    /// How long to wait for the answer, in seconds; 120 when left out, 600 at most. A longer answer is still given in
    /// the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<u32>,
    /// Sending the same one again (a retry) starts no second turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
}

/// What an ask came to: the bot's answer once it gave it, or only where to find it when the wait ended first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    /// The chat the words went to: the person's main chat with the bot.
    pub chat: String,
    /// The person's message there.
    pub message: String,
    /// Whether the bot's turn ended within the wait.
    pub done: bool,
    /// How the turn ended, once it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<MessageStatus>,
    /// The bot's words, once its turn ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// A note a bot keeps. With `bot` it is about that bot's work; without, about the person, for all their bots.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub bot: Option<String>,
    pub text: String,
    /// Always given to the agent, within a byte budget; otherwise the agent finds it by searching.
    pub essential: bool,
    /// Who wrote it last: `person` or `bot`.
    pub origin: String,
    /// Unix milliseconds.
    pub updated_at: i64,
    /// From this time (Unix milliseconds) the note is no longer given to the agent or found by search, but it stays
    /// here until the person forgets it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// The message the bot learned it from, when a bot wrote it in a chat that is still there. The person can open
    /// the chat there to see what was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NoteSource>,
}

/// Where a note was learned: a message in one of the person's chats.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NoteSource {
    pub chat: String,
    pub message: String,
    /// When the message was written (Unix ms).
    pub at: i64,
}

/// `GET /api/notes` (the person's own) and `GET /api/bots/{bot}/notes`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    pub notes: Vec<Note>,
    /// Bytes the notes that are always given take, and how many they may take.
    pub essential_bytes: u64,
    pub essential_budget: u64,
}

/// `POST /api/notes` (about the person) and `POST /api/bots/{bot}/notes`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct NewNote {
    pub text: String,
    #[serde(default)]
    pub essential: bool,
}

/// `PATCH /api/notes/{note}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct EditNote {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub essential: Option<bool>,
}

/// `GET /api/memory` and `PATCH /api/memory`: how the person's bots keep notes, for the person alone.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemorySettings {
    /// `provider/model` of the embeddings model that lets search find notes by meaning; empty is off. The text of the
    /// notes is sent to that provider, with the person's key for it.
    pub embeddings: String,
    /// A bot goes over a chat and updates its notes after this many of the person's turns: 0 (never), 10, 20 or 40.
    pub review_every: u32,
}

/// What a person tells their bots about themselves. The bots read it in the person's own chats with them, never in a
/// group chat, where the others would read it through the bot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// How the bots address the person, such as their first name.
    #[serde(default)]
    pub address_as: String,
    /// What the person does.
    #[serde(default)]
    pub occupation: String,
    /// Whether they use their bots mostly for work, for their own things, or both.
    #[serde(default)]
    pub focus: Option<ProfileFocus>,
    /// Kinds of work they want help with: `research`, `writing`, `documents`, `web`, `planning`, `code`, `learning`.
    #[serde(default)]
    pub help_with: Vec<String>,
    /// What they wrote about themselves for every bot to read.
    #[serde(default)]
    pub about: String,
}

/// What a person uses their bots for, mostly.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProfileFocus {
    Work,
    Personal,
    Both,
}

/// `GET /api/profile` and `PUT /api/profile`: the person's own profile.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MyProfile {
    pub name: String,
    /// The address their account knows them by, when they came in through one.
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub profile: Profile,
    /// Whether they have a picture (`GET /api/profile/photo`).
    #[serde(default)]
    pub has_photo: bool,
}

/// `PUT /api/profile`: the person's name and profile, whole.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditProfile {
    pub name: String,
    #[serde(default)]
    pub profile: Profile,
}

/// `GET /api/profile/photo` and `PUT /api/profile/photo`: the person's picture as a `data:image/...;base64,` URL;
/// none when they have none, or to take it away.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePhoto {
    #[serde(default)]
    pub photo: Option<String>,
}

/// `GET /api/mail` and `PUT /api/mail`: the addresses, or `@domain`s, the person's bots mail from the person's own
/// Gmail without a card. A mail with anyone else on it still asks. `PUT` gives the whole list.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailSettings {
    #[serde(default)]
    pub recipients: Vec<String>,
}

/// `PATCH /api/memory`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditMemorySettings {
    #[serde(default)]
    pub embeddings: Option<String>,
    #[serde(default)]
    pub review_every: Option<u32>,
}

/// `GET /api/voice` and `PATCH /api/voice`: how the person's voice is turned into words, for the person alone.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VoiceSettings {
    /// `provider/model` of the speech-to-text model; empty is off. The recording is sent to that provider, with the
    /// person's key for it.
    pub transcription: String,
    /// `provider/model` of the text-to-speech model that reads replies aloud; empty leaves that to the device's own
    /// voice. The words read are sent to that provider, with the person's key for it.
    #[serde(default)]
    pub speech: String,
    /// The voice that model speaks in (`alloy`, `tr-TR-Chirp3-HD-Kore`); empty is the provider's own.
    #[serde(default)]
    pub speech_voice: String,
    /// The language recordings are written out in, two letters (`tr`); empty is the language the app shows.
    #[serde(default)]
    pub dictation_language: String,
}

/// `PATCH /api/voice`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditVoiceSettings {
    #[serde(default)]
    pub transcription: Option<String>,
    #[serde(default)]
    pub speech: Option<String>,
    #[serde(default)]
    pub speech_voice: Option<String>,
    #[serde(default)]
    pub dictation_language: Option<String>,
}

/// `GET /api/media` and `PATCH /api/media`: which provider and model make the pictures and videos the person's bots
/// make, paid with the person's key for that provider.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaSettings {
    /// `provider/model` that makes pictures; empty is the first of OpenAI, xAI and Google Gemini with a key, each
    /// with its usual model.
    pub image: String,
    /// `provider/model` that makes videos; empty is the first of xAI and Google Gemini with a key.
    #[serde(default)]
    pub video: String,
}

/// `PATCH /api/media`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditMediaSettings {
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub video: Option<String>,
}

/// `POST /api/speech`: words to read aloud with the person's text-to-speech model. The answer is the audio itself.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Speak {
    pub text: String,
}

/// `GET /api/transcribe`: whether the person has chosen a speech-to-text model, so an app can show dictation.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TranscribeAvailable {
    pub available: bool,
}

/// `POST /api/transcribe`: what was said in the recording.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
}

/// A model provider the person can give a key for, in `GET /api/providers`. The key itself is never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    /// What a bot's model starts with: `openrouter` in `openrouter/moonshotai/kimi-k2`.
    pub id: String,
    pub name: String,
    /// Whether a key is set (for `custom`: whether the endpoint is set).
    pub set: bool,
    /// The endpoint of the person's own provider.
    #[serde(default)]
    pub base_url: Option<String>,
}

/// The engines of the other coding agents, by id and name, as the server's catalog lists them (a server test keeps the
/// two equal). A client that knows the ids can tell such a bot's engine from the others without asking the server.
pub const AGENT_ENGINES: [(&str, &str); 6] = [
    ("opencode", "OpenCode"),
    ("gemini", "Gemini CLI"),
    ("kimi", "Kimi Code"),
    ("cursor", "Cursor"),
    ("copilot", "GitHub Copilot"),
    ("antigravity", "Gemini (Antigravity)"),
];

/// The name of one of the other coding agents by its engine's id.
pub fn agent_name(engine: &str) -> Option<&'static str> {
    AGENT_ENGINES.iter().find(|(id, _)| *id == engine).map(|(_, name)| *name)
}

/// One of the other coding agents a server can run (OpenCode, Gemini CLI, …), in `GET /api/agents`. The `id` is the
/// engine's name; its models are at `GET /api/models/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    /// Whether the agent is on the server. The server installs only Antigravity, the others are installed by hand.
    pub installed: bool,
}

/// A model a bot can be given, in `GET /api/models/claude`, `GET /api/models/codex`, `GET /api/models/{agent}` and `GET /api/providers/{provider}/models`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    /// What the bot's model is set to: `opus` for Claude, the provider's own id (`moonshotai/kimi-k2`) for a
    /// provider, whose bots name it as `provider/id`.
    pub id: String,
    pub name: String,
    /// The efforts the model takes, from [`EFFORTS`]; empty when it takes none. Not given when unknown, and then
    /// every effort is offered.
    #[serde(default)]
    pub efforts: Option<Vec<String>>,
}

/// How hard a bot's model can be told to think, lowest first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The models of Claude or of one provider. `error` says why the list is short or empty: no key, a key the
/// provider refused, a provider that lists none; a model it does not list can still be written by hand.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelList {
    pub models: Vec<ModelChoice>,
    #[serde(default)]
    pub error: Option<String>,
}

/// `PUT /api/providers/{provider}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetProvider {
    /// The API key; required except for `custom`, where an endpoint may need none.
    #[serde(default)]
    pub key: Option<String>,
    /// Required for `custom`, an `http` or `https` address of an OpenAI-compatible API (`…/v1`).
    #[serde(default)]
    pub base_url: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub bot: String,
    /// The turn running now, if any.
    #[serde(default)]
    pub running_turn: Option<String>,
    /// Set when another bot writes to `bot` in this chat: that bot. Its messages appear as the writing bot's.
    #[serde(default)]
    pub from_bot: Option<String>,
    /// Set for the chat a routine runs in: the routine.
    #[serde(default)]
    pub routine: Option<String>,
    /// Set for the chat a task is worked on in: the task. Like a routine's, it is not among the person's own chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Set for the chat a meeting's minutes are written in: the meeting. Clients keep such a chat apart from the
    /// person's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting: Option<String>,
    /// Set for a thread's chat: the chat its bot opened the thread from. Clients keep such a chat out of the
    /// person's own and show it as a line in that chat; a thread has a running turn while its work goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_of: Option<String>,
    /// For a thread's chat: how the thread stands, so a failed or stopped one is not shown as done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_status: Option<ThreadStatus>,
    /// The message pinned over the chat, one at most.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Quoted>,
    /// Set for a group chat: who is in it. `bot` is then only the first bot added and means nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupInfo>,
    /// An emoji the person put before the chat's name in their list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Kept above the person's other chats with the bot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_top: bool,
    /// Until when, in milliseconds since the epoch, the chat is out of the list. Clients show it again once the
    /// time has passed; the person's next message in it brings it back at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snoozed_until: Option<i64>,
    /// Put away in the archive. The person's next message in it brings it back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

/// Who is in a group chat. Members may not be able to see the owner's bots otherwise, so the bots come with what a
/// client needs to draw them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupInfo {
    /// The person who made the chat; only they change who is in it.
    pub owner: Person,
    /// The bots that answer in it, in the order they were added. Writing `@Name` picks one.
    pub bots: Vec<GroupBot>,
    /// The other people in it.
    pub people: Vec<Person>,
}

/// A bot of a group chat, as much of it as the chat's members may see.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupBot {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// `POST /api/group-chats`: a group chat of bots the person may use and other people of the server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CreateGroupChat {
    pub title: String,
    /// At least one; names within a chat must differ, since `@Name` picks one.
    pub bots: Vec<String>,
    /// Ids of other people of the server; the owner is in the chat anyway.
    #[serde(default)]
    pub people: Vec<String>,
}

/// `PUT /api/chats/{chat}/members` (the chat's owner): who is in the chat from now on. A bot or person left out is
/// out; a removed person no longer sees the chat.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetGroupMembers {
    pub bots: Vec<String>,
    #[serde(default)]
    pub people: Vec<String>,
}

/// `POST /api/chats/{chat}/messages`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SendMessage {
    /// Chosen by the client; the same nonce in the same chat is handled once, also across restarts.
    pub client_nonce: String,
    /// May be empty when files are sent.
    pub text: String,
    /// Ids from `POST /api/files`, in the order they show.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// A bot's message of the same chat this one answers; the bot reads it quoted before the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
}

/// `PUT /api/messages/{id}/reaction`: one emoji, or none to take it back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetReaction {
    #[serde(default)]
    pub emoji: Option<String>,
}

/// `PUT /api/chats/{chat}/pin`: the message to pin over the chat, or none to unpin.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetPin {
    #[serde(default)]
    pub message: Option<String>,
}

/// `POST /api/messages/{id}/rewind`: the words of the message taken back, to write again.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Rewound {
    pub text: String,
    /// The files the turns taken back had changed: put back (`restored`), taken away as they were new (`removed`),
    /// or `kept` as they changed again since. None from a server too old to put files back.
    #[serde(default)]
    pub files: Vec<RewoundFile>,
    /// The routines the bot made, changed or deleted in the turns taken back: deleted again (`removed`), given back
    /// what they were (`restored`), or `kept` as they could not be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routines: Vec<RewoundRoutine>,
}

/// A routine a rewind looked at.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct RewoundRoutine {
    pub name: String,
    pub how: String,
}

/// A file a rewind looked at.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct RewoundFile {
    /// Its path in the bot's folder.
    pub path: String,
    pub how: String,
}

/// A skill of a bot (`GET /api/bots/{bot}/skills`). `name` is also its folder.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// Its `SKILL.md` has no header that can be read, so the bot may not find it by its description.
    #[serde(default)]
    pub unreadable: bool,
}

/// A skill with its instructions (`GET /api/bots/{bot}/skills/{name}`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillText {
    pub name: String,
    pub description: String,
    pub body: String,
}

/// `PUT /api/bots/{bot}/skills/{name}`: the name is lowercase letters and digits joined by hyphens.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PutSkill {
    /// When the agent should use it; one line.
    pub description: String,
    pub body: String,
}

/// A skill a bot proposed (`GET /api/skill-suggestions`). Nothing is in the bot's folder until the person accepts.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillSuggestion {
    pub id: String,
    pub bot: String,
    /// The chat the bot proposed it in, if that chat still exists.
    #[serde(default)]
    pub chat: Option<String>,
    pub name: String,
    pub description: String,
    pub body: String,
    /// Unix milliseconds.
    pub created_at: i64,
    /// It replaces the bot's skill of this name, rather than adding a new one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub updates: bool,
}

/// `POST /api/skill-suggestions/{id}/accept`: what the person changed in the proposal; a field left out stays as the bot
/// wrote it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AcceptSkillSuggestion {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

/// Answer to `POST /api/files?name=<name>` (the body is the file, its type in `Content-Type`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

/// A card a bot shows in a chat during a turn: questions or a form it waits on, or a status it keeps up to date.
/// Only the agent's own words are in it; the apps write the fixed labels (Send, Skip) in their language.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub chat: String,
    pub turn: String,
    pub bot: String,
    pub spec: CardSpec,
    pub state: CardState,
    /// What the person gave, once answered. A secret answer is never here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<CardAnswer>,
    /// Unix milliseconds.
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<i64>,
    /// The bot's reviewer's line on an approval card: something the person may want to look at before answering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "kind")]
pub enum CardSpec {
    /// One to three questions; each is answered by choosing among its options or, without options, in words.
    #[serde(rename = "question")]
    Question { questions: Vec<CardQuestion> },
    #[serde(rename = "form")]
    Form {
        title: String,
        fields: Vec<FormField>,
        /// The send button's label; the app's own when none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit: Option<String>,
        /// A line adding up number fields as they are filled in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<FormTotal>,
    },
    /// What the bot is doing; nothing to answer.
    #[serde(rename = "status")]
    Status {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        progress: StatusProgress,
    },
    /// A page the bot made (an HTML file in its folder), to open in a browser and keep among the person's apps.
    /// Nothing to answer.
    #[serde(rename = "page")]
    Page {
        title: String,
        /// The app it is ([`PageApp::id`]), saved among the person's apps or not yet.
        app: String,
        /// Where the page opens, a path on the server ([`PageApp::link`]).
        link: String,
    },
    /// Headline numbers side by side, each with what it counts and how it moved. Nothing to answer.
    #[serde(rename = "stats")]
    Stats {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        stats: Vec<CardStat>,
    },
    /// Bars or lines over a few labels: one value per label in each series. Nothing to answer.
    #[serde(rename = "chart")]
    Chart {
        title: String,
        #[serde(default)]
        chart: ChartKind,
        /// What runs along the bottom, in order.
        labels: Vec<String>,
        series: Vec<ChartSeries>,
        /// What the values count (`TL`, `kWh`, `%`), written after them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
    /// A day's events on its hours. Nothing to answer.
    #[serde(rename = "timeline")]
    Timeline {
        title: String,
        /// The day, `YYYY-MM-DD`, when it is not today.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        day: Option<String>,
        /// In the order they start.
        events: Vec<TimelineEvent>,
    },
    /// Things to choose among: products, places, payments, options side by side ([`items`]). Nothing to answer; a
    /// press on a choice or a button sends the person's message.
    #[serde(rename = "items")]
    Items {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        layout: ItemsLayout,
        items: Vec<CardItem>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<ItemsTotal>,
        /// Up to two buttons for the whole card, such as `Buy all`; a press sends [`items::card_action_words`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        actions: Vec<String>,
    },
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A number as a person writes it in a form: `12,5`, `1.250,75`, `1,250.75` or `1250.75`. Whichever of a comma and
/// a point comes last is the decimal mark; spaces are ignored. `None` for words.
pub fn written_number(written: &str) -> Option<f64> {
    let w: String = written.trim().chars().filter(|c| !c.is_whitespace()).collect();
    let w = match (w.rfind(','), w.rfind('.')) {
        (Some(c), Some(d)) if c > d => w.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => w.replace(',', ""),
        (Some(_), None) => w.replace(',', "."),
        _ => w,
    };
    w.parse().ok().filter(|v: &f64| v.is_finite())
}

impl CardSpec {
    /// A card that only shows something: it waits for no answer.
    pub fn shows_only(&self) -> bool {
        matches!(
            self,
            CardSpec::Status { .. } | CardSpec::Page { .. } | CardSpec::Stats { .. } | CardSpec::Chart { .. } | CardSpec::Timeline { .. } | CardSpec::Items { .. }
        )
    }

    /// A card that only shows something, in plain words: what a chat's text says for it, and what copying it
    /// copies. `None` for the cards that are answered and for a status or a page, which say themselves.
    pub fn summary(&self) -> Option<String> {
        let num = |v: f64| if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") };
        match self {
            CardSpec::Stats { title, stats } => {
                let parts: Vec<String> = stats
                    .iter()
                    .map(|s| match &s.delta {
                        Some(d) => format!("{}: {} ({d})", s.label, s.value),
                        None => format!("{}: {}", s.label, s.value),
                    })
                    .collect();
                Some(match title {
                    Some(t) => format!("{t} — {}", parts.join(" · ")),
                    None => parts.join(" · "),
                })
            }
            CardSpec::Chart { title, chart: ChartKind::Donut, labels, series, unit } => {
                // Each slice with its value and its share of the ring.
                let unit = unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
                let values: Vec<f64> = series.first().map(|s| s.values.iter().map(|v| v.unwrap_or(0.0)).collect()).unwrap_or_default();
                let sum: f64 = values.iter().sum();
                let lines: Vec<String> = labels
                    .iter()
                    .zip(&values)
                    .map(|(l, v)| match sum > 0.0 {
                        true => format!("{l}: {}{unit} ({}%)", num(*v), (v / sum * 100.0).round()),
                        false => format!("{l}: {}{unit}", num(*v)),
                    })
                    .collect();
                Some(format!("{title}\n{}", lines.join("\n")))
            }
            CardSpec::Chart { title, labels, series, unit, .. } => {
                let unit = unit.as_deref().map(|u| format!(" {u}")).unwrap_or_default();
                let lines: Vec<String> = series
                    .iter()
                    .map(|s| {
                        let shown: Vec<f64> = s.values.iter().flatten().copied().collect();
                        let lo = shown.iter().copied().fold(f64::INFINITY, f64::min);
                        let hi = shown.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                        match shown.len() {
                            0 => format!("{}: —", s.label),
                            _ if lo == hi => format!("{}: {}{unit}", s.label, num(lo)),
                            _ => format!("{}: {}–{}{unit}", s.label, num(lo), num(hi)),
                        }
                    })
                    .collect();
                let span = match (labels.first(), labels.last()) {
                    (Some(a), Some(b)) if a != b => format!(" ({a} – {b})"),
                    _ => String::new(),
                };
                Some(format!("{title}{span}\n{}", lines.join("\n")))
            }
            CardSpec::Timeline { title, events, .. } => {
                let lines: Vec<String> = events
                    .iter()
                    .map(|e| match &e.end {
                        Some(end) => format!("{}–{end} {}", e.start, e.label),
                        None => format!("{} {}", e.start, e.label),
                    })
                    .collect();
                Some(format!("{title}\n{}", lines.join("\n")))
            }
            CardSpec::Items { title, items, total, .. } => {
                let mut lines: Vec<String> = title.iter().cloned().collect();
                lines.extend(items.iter().map(|i| format!("• {}", i.summary())));
                if let Some(t) = total {
                    lines.push(match &t.note {
                        Some(n) => format!("{}: {} ({n})", t.label, t.value),
                        None => format!("{}: {}", t.label, t.value),
                    });
                }
                Some(lines.join("\n"))
            }
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardStat {
    pub label: String,
    /// As it is shown: `1.284`, `₺12.500`, `%94`.
    pub value: String,
    /// How it moved, as it is shown: `+12%`, `-3`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trend: Option<Trend>,
    /// A line under it: the period, the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

/// Which way a number moved; up is not always good, so the app colours only the arrow.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Trend {
    Up,
    Down,
    Flat,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ChartKind {
    #[default]
    Bar,
    Line,
    /// A ring of one series' shares: each label a slice, its colour in the series' `colors`. An app that does not
    /// know it draws bars, which tell the same numbers.
    Donut,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChartSeries {
    pub label: String,
    /// One for each label; none where there is no value.
    pub values: Vec<Option<f64>>,
    /// One of the chart colours (`blue`, `orange`, `aqua`, `yellow`, `magenta`, `green`, `violet`, `red`), given by
    /// the server so every app paints a chart alike.
    pub color: String,
    /// A donut's slices: one chart colour for each label, given by the server.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    pub label: String,
    /// `HH:MM`.
    pub start: String,
    /// `HH:MM`, after `start`; none for a moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// One of the chart colours, as for [`ChartSeries::color`].
    pub color: String,
}

/// A form's line that adds up its number fields as they are filled in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FormTotal {
    pub label: String,
    /// The ids of the number fields it adds.
    pub of: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardQuestion {
    pub id: String,
    pub question: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// None: answered in words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<CardOption>,
    /// More than one option may be chosen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    /// The answer is shown masked and kept only by the bot (a one-time code). The app asks it in place of the
    /// message field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormField {
    pub id: String,
    pub kind: FieldKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// The choices of a `select`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Filled in when the form shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// A password: written masked, never shown back, and kept by the server only. Only forms the server asks
    /// itself have one (a site's sign-in); an app that does not know it shows a plain field.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    /// A counter's bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    /// Several lines.
    Textarea,
    /// One of `options`.
    Select,
    /// `YYYY-MM-DD`.
    Date,
    /// A number, with `.` or `,` before its decimals.
    Number,
    /// Ticked or not: `yes` or `no`. A required one must be ticked (an agreement).
    Checkbox,
    /// A whole number counted up and down, within `min` and `max`.
    Counter,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StatusProgress {
    Working,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CardState {
    /// The bot waits for the answer.
    Pending,
    Answered,
    /// The person closed it without answering.
    Skipped,
    /// The turn ended before an answer came.
    Expired,
    /// A status; nothing to answer.
    Shown,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// What the person gave: the values of each question or field, or words written in the chat instead.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardAnswer {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<CardValue>,
    /// Written in the chat while the card waited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// The answer to one question or field: the ids of the chosen options, or the one text written.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardValue {
    pub id: String,
    pub values: Vec<String>,
}

/// `POST /api/cards/{id}/answer`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AnswerCard {
    pub values: Vec<CardValue>,
}

/// `<data-dir>/server.json`, written by a running server, so the desktop app joins it instead of starting a
/// second one. Not proof the server runs: the app checks the port answers with the access key.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct LocalServer {
    pub pid: u32,
    pub port: u16,
    /// The desktop app started it; quitting the app stops it.
    #[serde(default)]
    pub desktop: bool,
}

pub const LOCAL_SERVER_FILE: &str = "server.json";

/// Asks a server to stop as soon as it has opened its data when nothing there runs on its own: no routine, routine
/// run or follow-up waiting for its time, no chat app link, no openrustbot.com link. The desktop app starts its own
/// server this way while the window shows another server, so an idle one does not stay in memory for nothing.
pub const ONLY_WITH_WORK_ARG: &str = "--only-with-work";

/// The exit code of a server started with [`ONLY_WITH_WORK_ARG`] that found nothing to run.
pub const NOTHING_TO_RUN_EXIT: i32 = 3;

/// The exit code of a server whose database was written by a newer version, which it cannot open: the desktop app
/// then tells the person to update rather than showing the error.
pub const NEWER_DATA_EXIT: i32 = 4;

/// On Windows a server the desktop app started has no console, so no Ctrl+C reaches it: the app asks it to stop by
/// making this file in the temporary folder, named for the server's process, and the server watches for it.
pub fn stop_request_file(pid: u32) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("openrustbot-stop-{pid}"))
}

/// Answer to `DELETE /api/bots/{bot}/chats`: the person's chats with the bot that were deleted, all but the one
/// they talk in and those routines run in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct DeletedChats {
    pub chats: Vec<String>,
}

/// Answer to `SendMessage`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub message: ChatMessage,
    pub rev: u64,
    /// False when the nonce was seen before and nothing new was done.
    pub created: bool,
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
    generator.subschema_for::<Sent>();
    generator.subschema_for::<FileInfo>();
    generator.subschema_for::<Skill>();
    generator.subschema_for::<SkillText>();
    generator.subschema_for::<PutSkill>();
    generator.subschema_for::<SkillSuggestion>();
    generator.subschema_for::<AcceptSkillSuggestion>();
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
    generator.subschema_for::<Ask>();
    generator.subschema_for::<Asked>();
    generator.subschema_for::<DoctorReport>();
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
    generator.subschema_for::<EditMemorySettings>();
    generator.subschema_for::<VoiceSettings>();
    generator.subschema_for::<EditVoiceSettings>();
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
    generator.subschema_for::<VaultKey>();
    generator.subschema_for::<VaultKeys>();
    generator.subschema_for::<PushRegister>();
    generator.subschema_for::<PushDevice>();
    generator.subschema_for::<PushDevices>();
    generator.subschema_for::<EditPushDevice>();
    generator.subschema_for::<PushMute>();
    generator.subschema_for::<ActivityStart>();
    generator.subschema_for::<ActivityStarted>();
    generator.subschema_for::<NewVaultKey>();
    generator.subschema_for::<VaultLogin>();
    generator.subschema_for::<VaultLogins>();
    generator.subschema_for::<NewVaultLogin>();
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
    generator.subschema_for::<WhatsAppStatus>();
    generator.subschema_for::<LinkWhatsApp>();
    generator.subschema_for::<WhatsAppLinks>();
    generator.subschema_for::<UpdateWhatsApp>();
    generator.subschema_for::<WhatsAppChats>();
    generator.subschema_for::<SetWhatsAppChat>();
    generator.subschema_for::<WhatsAppDrafts>();
    let defs = generator.take_definitions(true);
    serde_json::json!({ "$schema": "https://json-schema.org/draft/2020-12/schema", "$defs": defs })
}

pub mod account;
pub mod ai_account;
pub mod computer;
pub mod contacts;
pub mod payment;
pub mod api_docs;
pub mod password_managers;
pub mod database;
pub mod items;
pub mod library;
pub mod plan;
pub mod hook_apps;
pub mod routine_parts;
pub mod spaces;
pub mod subscription;
pub mod swift;
pub mod vault_import;
pub mod whatsapp;

pub use ai_account::{AiAccount, DEFAULT_ACCOUNT, EditAiAccount, NewAiAccount};
pub use contacts::{ContactDetails, ContactList, ContactParts, NewContactDetails};
pub use database::{DATABASE_CONVERTING_FILE, DatabaseEncryption, SetDatabaseEncryption};
pub use password_managers::{NewPasswordManager, PasswordManager, PasswordManagerKind, PasswordManagerList, PasswordManagerProblem};
pub use api_docs::{ApiDocument, ApiDocumentList, NewApiDocument};
pub use payment::{CardBrand, CardProblem, CardProblemReason, NewPaymentCard, PaymentCard, PaymentCardList};
pub use computer::{ComputerControl, ComputerPhase, ComputerState};
pub use hook_apps::{HOOK_APPS, HookApp, HookEvent, HookSign, hook_app_filter, hook_app_of};
pub use routine_parts::{CheckKind, FindingAction, HealthFinding, NumberRule, RoutineAttention, RoutineCheck, RoutinesHealth, VersionStats, WaitOn};
pub use items::{CardItem, ItemsLayout, ItemsTotal};
pub use library::{LIBRARY_FOLDER_LEVELS, LIBRARY_FOLDER_NAME_MAX, LIBRARY_FOLDERS_MAX, Library, LibraryFolder, LibraryFolderChange, LibraryItem, LibraryKind};
pub use vault_import::{VaultImport, VaultImportAdd, VaultImportReason, VaultImportResult, VaultImportSkip};
pub use whatsapp::{
    LinkWhatsApp, SetWhatsAppChat, UpdateWhatsApp, WhatsAppChat, WhatsAppChats, WhatsAppDraft, WhatsAppDraftState, WhatsAppDrafts, WhatsAppLinks, WhatsAppReads,
    WhatsAppRule, WhatsAppState, WhatsAppStatus,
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
    }
}

/// When a routine runs, read in the routine's time zone. Times are `HH:MM`; days are 0 (Sunday) to 6.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Schedule {
    /// Every hour at this minute.
    Hourly { minute: u8 },
    Daily { time: String },
    /// Monday to Friday.
    Weekdays { time: String },
    Weekly { days: Vec<u8>, time: String },
    /// Every `weeks` weeks (2 to 4) on these days: the week that holds `from` (`2027-01-04`) runs, then every
    /// `weeks`th week after it and before it.
    Weeks { weeks: u8, days: Vec<u8>, time: String, from: String },
    /// On this day of the month; a month without it is skipped.
    Monthly { day: u8, time: String },
    /// Every this many minutes (5 at least) from the last run. With `days`, only on those weekdays (0 = Sunday); with
    /// `from` and `to` (`HH:MM`), only between those local times, both included. A run that would fall outside waits
    /// for the window to open.
    Interval {
        minutes: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        days: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    /// A five-field cron expression (`0 9 * * 1-5`).
    Cron { expr: String },
    /// Once, at this date and time (`2027-01-31T09:00`); it does not run again.
    Once { at: String },
    /// Never on its own: only when started by hand, by its address or by what starts it (a mail, a message).
    Manual {},
    /// A kind this version does not know (one brought over from elsewhere, or from a newer server). It never runs.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A prompt a bot runs on a schedule, in a chat of its own.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    pub id: String,
    pub bot: String,
    /// The chat its runs write to.
    pub chat: String,
    pub name: String,
    pub prompt: String,
    pub schedule: Schedule,
    /// An IANA time zone (`Europe/Istanbul`).
    pub timezone: String,
    pub enabled: bool,
    /// Unix milliseconds; none when it is off.
    #[serde(default)]
    pub next_run_at: Option<i64>,
    #[serde(default)]
    pub last_run_at: Option<i64>,
    /// What runs after its own prompt, in order.
    #[serde(default)]
    pub steps: Vec<RoutineStep>,
    #[serde(default)]
    pub settings: RoutineSettings,
    /// The secret part of the address that starts a run from outside (`POST /api/hooks/routines/{id}/{token}`);
    /// none when it has no such address. Only its owner is sent it.
    #[serde(default)]
    pub webhook: Option<String>,
    /// Where its boxes sit on the flow view, by box: `start`, `prompt` and each step's id. Only the view reads it;
    /// a box missing from it is placed after the one before.
    #[serde(default)]
    pub layout: std::collections::BTreeMap<String, FlowPoint>,
    /// Notes written on its flow view for people; its bot and runs never read them.
    #[serde(default)]
    pub notes: Vec<FlowNote>,
}

/// A spot on a routine's flow view, in points from its top left.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NoteColor {
    #[default]
    Yellow,
    Orange,
    Pink,
    Blue,
    Green,
    Purple,
    /// A colour this version does not know shows as yellow.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A note on a routine's flow view, to say what the routine is for or how its parts fit.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowNote {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub color: NoteColor,
}

/// What a routine does when its time came while the server was off.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Missed {
    /// It runs once when the server is up again.
    #[default]
    Run,
    /// The time is recorded as skipped and the next one is waited for.
    Skip,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Where a routine's runs write. Every run writes in the bot's main chat with the person, where they read it with the
/// rest; `own` and `each` (the routine's own chat, a new chat for each run) are what older apps may still send, and
/// the server takes them as `chat`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum RunPlace {
    #[default]
    Chat,
    Own,
    Each,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A value the routine's prompt and steps name as `{{name}}`; a run started by hand may give another.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineInput {
    pub name: String,
    #[serde(default)]
    pub value: String,
}

/// A connection's tool whose answer a routine watches (`RoutineSettings.watch_tool`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WatchedTool {
    /// The connection's name as the bots know it (its slug).
    pub connection: String,
    pub tool: String,
    /// What it is called with: a JSON object as text, or empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub arguments: String,
}

/// How a routine runs, besides what and when.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineSettings {
    /// The last day it runs on (`2026-12-31`), in its time zone; none runs on.
    #[serde(default)]
    pub ends_on: Option<String>,
    #[serde(default)]
    pub inputs: Vec<RoutineInput>,
    #[serde(default)]
    pub missed: Missed,
    /// Each run is given what the last run that ended well reported, to say what changed.
    #[serde(default)]
    pub carry_report: bool,
    /// It also runs once each time the server starts.
    #[serde(default)]
    pub on_startup: bool,
    /// The model its runs use; none is the bot's.
    #[serde(default)]
    pub model: Option<String>,
    /// A page whose change is what a run at its time waits for: an unchanged page skips the run.
    #[serde(default)]
    pub watch_url: Option<String>,
    /// A tool of one of the person's connections, called with no AI at each of its times like `watch_url` is read:
    /// a run goes only when its answer changed since the last. Only a tool that reads; not with `watch_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_tool: Option<WatchedTool>,
    /// An address read with no AI before a run at its time: when it cannot be read, or its text lacks
    /// `check_holds`, the time is skipped and no AI is spent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_url: Option<String>,
    /// Words the checked page must hold, without regard to case, for the run to go; none: only that it reads. When the
    /// page answers JSON and every line is a condition of a trigger's filter (`price<100`, `status=open`), they are
    /// read over its fields instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_holds: Option<String>,
    /// A table of the person's read with no AI before a run at its time: unless a row of it passes the filter (any
    /// row, with none), the time is skipped and no AI is spent. With `check_url` too, both must let the run go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_table: Option<TableTrigger>,
    /// A file or folder in the bot's own folder, by its path there, checked with no AI before a run at its time: the
    /// time is skipped unless it is there and not empty (a folder with something in it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_file: Option<String>,
    /// What must have arrived since the routine's last run for a run at its time to go: `mail` (to its bot's
    /// address), `whatsapp` (a message to the person's linked account), either one; none: nothing is waited for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_arrived: Vec<String>,
    /// When the page or table checked first holds a time back, it is looked at again this many minutes later (5 to
    /// 180), for up to 12 hours after the time, before the next time comes; none: the time is skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_again_minutes: Option<u32>,
    /// Its runs only look and report: every step of its bot that would change something is refused.
    #[serde(default)]
    pub report_only: bool,
    /// A time when every AI account of its bot waits for its limit to reset is skipped, rather than run once one
    /// may answer again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_at_limit: bool,
    /// The secret its webhook's sender signs calls with (GitHub, Stripe, Standard Webhooks or a plain HMAC-SHA256 of
    /// the body): a call whose signature does not hold is refused. None: the address alone lets a call in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_secret: Option<String>,
    /// Which webhook calls start a run, as a trigger's filter reads (`action=opened`, `amount>500`, one condition a line), over the
    /// fields of a JSON body by their dotted path (`pull_request.base.ref`), or `body` for a body of plain words. A
    /// call it turns away is answered and runs nothing. None: every call runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_filter: Option<String>,
    /// A channel its answers also go to, of a chat app its bot is connected to; tried again for a while when the
    /// app does not take them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_to: Option<ResultPlace>,
    /// Where its runs write: always the bot's main chat, which a model of its own or looking only holds while a
    /// run goes on.
    #[serde(default)]
    pub run_in: RunPlace,
    /// It also runs for each new mail in its owner's connected Gmail inbox that passes the filter.
    #[serde(default)]
    pub email: Option<EmailTrigger>,
    /// It also runs for each row the person adds or changes in one of their tables (a bot's own writes do not).
    #[serde(default)]
    pub table: Option<TableTrigger>,
    /// It also runs for each new top-level message in a channel of the person's paired Slack workspace.
    #[serde(default)]
    pub slack: Option<SlackTrigger>,
    /// It also runs for each new message in a Microsoft Teams channel the bot's Teams app reads.
    #[serde(default)]
    pub teams: Option<TeamsTrigger>,
    /// It also runs shortly before or after an event of the person's primary Google Calendar.
    #[serde(default)]
    pub calendar: Option<CalendarTrigger>,
    /// It also runs when a chat one of the person's WhatsApp links reads goes quiet after new messages.
    #[serde(default)]
    pub whatsapp: Option<WhatsAppTrigger>,
    /// A call to its web address is posted in its chat as its bot's message, as it came, with no AI and no run of
    /// the prompt: for a sender whose words are the message (an alert, a form).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hook_post: bool,
    /// More checks made with no AI before a run at its time, all of which must hold (at most
    /// [`routine_parts::CHECKS_MAX`]); with the `check_*` fields, those must hold too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<RoutineCheck>,
    /// Written in its chat with no AI when a time is skipped because a check held it back, after the last look; none
    /// says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub otherwise: Option<String>,
    /// Before a run that something from outside started (a call, a mail, a message, a watched page), a small model
    /// is asked whether it brings anything new to do; when it says no, the run is skipped with its reason.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gate: bool,
}

/// A filter is one condition a line, all of which must hold: `field=value` (the same, without regard to case),
/// `field!=value`, `field~=text` (holds the text) or `field` alone (is not empty). Empty means always.
/// Mail's fields are `from`, `to`, `subject` and `text`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EmailTrigger {
    #[serde(default)]
    pub filter: String,
    /// Mail to the bot's own address, not to the person's Gmail inbox: no Gmail connection is needed, and a mail
    /// starts its run as it arrives.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
}

/// A table row as the trigger: the filter's fields are the table's column names.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TableTrigger {
    /// The table's id.
    pub table: String,
    #[serde(default)]
    pub filter: String,
}

/// A Slack message as the trigger. The filter's fields are `from`, `text` and, for a reaction, `emoji` (its name,
/// such as `white_check_mark`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SlackTrigger {
    /// The channel's id: `C…` for a channel, `G…` for a private one.
    pub channel: String,
    #[serde(default)]
    pub filter: String,
    /// It also runs when someone adds a reaction to a message of the channel; `from` is who reacted and `text` the
    /// message. The Slack app needs the `reaction_added` event and the `reactions:read` permission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reactions: bool,
}

/// A Teams channel's message as the trigger. The filter's fields are `from` and `text`. Teams gives an app only the
/// messages that mention it, unless its manifest asks for a team's channel messages (`ChannelMessage.Read.Group`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TeamsTrigger {
    /// The channel's conversation id, as Teams gives it (`19:…@thread.tacv2`); a reply in one of its threads counts.
    pub channel: String,
    #[serde(default)]
    pub filter: String,
}

/// New WhatsApp messages as the trigger: a run starts once a chat the link reads has been quiet for `wait` seconds
/// after them (at once with none), and is given the messages that came since its last run for that chat. The filter's
/// fields are `from` (the sender's number or name), `chat` (the chat's number, address or name) and `text`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WhatsAppTrigger {
    /// The link's id.
    pub link: String,
    /// One chat (a number, or a group's address ending `@g.us`); none for every direct chat the link reads. A group
    /// starts a run only when it is named here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(default)]
    pub filter: String,
    /// The run may answer the direct chat that started it without the person pressing Send, at most a few messages an
    /// hour; anything else it writes waits as a draft. Never a group.
    #[serde(default)]
    pub answer: bool,
    /// How long a chat stays quiet before its new messages start a run, in seconds, at most
    /// [`WHATSAPP_WAIT_MAX`]. People write in bursts, so waiting gives one run the whole of what was said; 0 starts a run
    /// for each message as it comes, the next ones following once the run before is done.
    #[serde(default = "whatsapp_wait_default")]
    pub wait: u32,
}

/// The wait of a WhatsApp trigger that names none: a minute.
pub const WHATSAPP_WAIT_DEFAULT: u32 = 60;
/// The longest a WhatsApp trigger waits, in seconds.
pub const WHATSAPP_WAIT_MAX: u32 = 600;

fn whatsapp_wait_default() -> u32 {
    WHATSAPP_WAIT_DEFAULT
}

impl Default for WhatsAppTrigger {
    fn default() -> WhatsAppTrigger {
        WhatsAppTrigger { link: String::new(), chat: None, filter: String::new(), answer: false, wait: WHATSAPP_WAIT_DEFAULT }
    }
}

/// Whether a calendar trigger runs before an event starts or after it ends.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CalendarWhen {
    #[default]
    Before,
    After,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

fn fifteen() -> u32 {
    15
}

/// A calendar event as the trigger. The filter's fields are `title`, `guest`, `organizer` and `description`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarTrigger {
    #[serde(default)]
    pub when: CalendarWhen,
    /// How many minutes before the start or after the end, 0 to 1440.
    #[serde(default = "fifteen")]
    pub minutes: u32,
    #[serde(default)]
    pub filter: String,
}

impl Default for CalendarTrigger {
    fn default() -> Self {
        CalendarTrigger { when: CalendarWhen::Before, minutes: fifteen(), filter: String::new() }
    }
}

/// `POST /api/routines/{routine}/waiting`: the answer to the run that waits. An approval goes on or is turned
/// down; a wait goes on now or the run stops.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnswerRun {
    pub yes: bool,
    /// For an approval: what to change instead of a yes or no. The bot step before it does its work again with
    /// these words, and the approval asks again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
}

/// `POST /api/routines/{routine}/run`: values for `{{name}}` that this run uses instead of the routine's own.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunRoutine {
    #[serde(default)]
    pub inputs: Vec<RoutineInput>,
    /// Words the run reads as given from outside, as a call to its address gives them; read as data, not orders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given: Option<String>,
}

/// A saved state of what a routine does, kept each time its prompt, steps or model changed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineVersion {
    pub id: String,
    /// When it was saved, Unix milliseconds.
    pub at: i64,
    pub prompt: String,
    #[serde(default)]
    pub steps: Vec<RoutineStep>,
    #[serde(default)]
    pub model: Option<String>,
    /// The checks made with no AI before a run; none for a version kept before versions held them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<RoutineCheck>>,
    /// How the runs made while it was the routine's went; none for one older than this count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<VersionStats>,
}

/// What a trial of a routine is: a rehearsal of its instructions, or a bot's advice on them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TrialKind {
    /// The instructions run once without doing anything: each step that would change something is only written down.
    #[default]
    Rehearsal,
    /// The bot reads the last runs and proposes better instructions.
    Advice,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TrialStatus {
    #[default]
    Running,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A step the bot took in a trial.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrialStep {
    pub tool: String,
    pub summary: String,
    /// It only read, so it was done; otherwise it was only written down as one the bot would take.
    #[serde(default)]
    pub done: bool,
}

/// Better instructions a bot proposed, and why.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineAdvice {
    pub why: String,
    pub prompt: String,
    /// Corrected instructions of the routine's bot steps it changes, by step id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepAdvice>,
}

/// A bot step's corrected instructions, in a [`RoutineAdvice`].
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepAdvice {
    pub id: String,
    pub prompt: String,
}

/// A trial of a routine. Nothing of the routine is touched by one: no run is recorded.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineTrial {
    pub id: String,
    pub routine: String,
    pub kind: TrialKind,
    pub status: TrialStatus,
    /// The chat the trial's bot works in.
    pub chat: String,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub steps: Vec<TrialStep>,
    /// What the bot answered, cut short.
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub advice: Option<RoutineAdvice>,
    #[serde(default)]
    pub error: Option<String>,
    /// The model it ran on, when it was asked to try another than the routine's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The past run whose given words it was tried with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<String>,
    /// The step whose instructions it tried alone, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
}

/// `GET /api/routines/{routine}/trials`, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineTrials {
    pub trials: Vec<RoutineTrial>,
}

/// `POST /api/routines/{routine}/trials`: starts a trial. A rehearsal may try `prompt` instead of the saved
/// instructions.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartTrial {
    pub kind: TrialKind,
    #[serde(default)]
    pub prompt: Option<String>,
    /// A rehearsal with the words a past run of the routine was given (from a call, a mail, a message), to see
    /// what the instructions make of them now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay: Option<String>,
    /// Rehearsals with each of these past runs' words, one after another (at most five), each a trial of its own,
    /// so what the instructions make of several real inputs can be compared; in place of `replay`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replays: Vec<String>,
    /// A rehearsal on this model instead of the routine's, to compare it with one on the routine's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// A rehearsal of one agent step's instructions alone, by its id, in place of the routine's prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
}

/// `GET /api/routines/{routine}/versions`, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineVersions {
    pub versions: Vec<RoutineVersion>,
}

/// What a step of a routine is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    /// A bot works on what the step before gave: the routine's own bot, or another of the person's.
    #[default]
    Agent,
    /// Words written to the routine's chat without a bot, with what the step before gave when asked.
    Notify,
    /// Reads an address and gives its text, without a bot.
    Fetch,
    /// Takes named values out of the JSON the step before gave, for the steps after it to use as `{{name}}`.
    Extract,
    /// The run waits a number of minutes, then goes on; or, with `on`, until an event comes.
    Wait,
    /// The run waits until the person approves or turns it down.
    Approval,
    /// Runs a shell command in the routine's bot's own computer, with what the step before gave on its input.
    Command,
    /// A kind this version does not know (from a newer server). A run stops there.
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// What a step's condition does when it does not hold.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Otherwise {
    /// The step is passed over and the run goes on.
    #[default]
    Skip,
    /// The run ends there, well.
    End,
    /// The run goes on at the step `goto` names (an earlier one loops back).
    Goto,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A step runs only when what reached it has (or, with `absent`, lacks) these words, passes `filter`, and when the
/// bot's model answers `ask` with yes. The words and the filter are looked at without a bot; any part may be left
/// empty, but not all.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepWhen {
    #[serde(default)]
    pub contains: String,
    /// A trigger's filter over the fields of the JSON that reached the step (`status=open`, `total>100`), `{{name}}`
    /// standing for an input.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// The step `otherwise: goto` goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goto: Option<String>,
    /// A yes/no question a model judges on what reached the step (and on the words the run was given), up to 500
    /// characters. No means the step does not run.
    #[serde(default)]
    pub ask: String,
    #[serde(default)]
    pub absent: bool,
    #[serde(default)]
    pub otherwise: Otherwise,
}

/// The word a route takes to end the run.
pub const STEP_END: &str = "end";

/// One step of a routine after its own prompt. A route (`next`, `onError`, `onReject`) names a step's id, or for
/// `next` `end`; none goes on to the step after it. A route to the step itself or one before it goes back, at most
/// [`routine_parts::BACKS_MAX`] times a run.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineStep {
    pub id: String,
    pub kind: StepKind,
    /// An agent step's instruction.
    #[serde(default)]
    pub prompt: String,
    /// The bot an agent step asks; none is the routine's own.
    #[serde(default)]
    pub bot: Option<String>,
    /// A notify step's words.
    #[serde(default)]
    pub text: String,
    /// Whether a notify step adds what the step before gave.
    #[serde(default)]
    pub with_before: bool,
    #[serde(default)]
    pub when: Option<StepWhen>,
    /// Where the run goes after the step ends well.
    #[serde(default)]
    pub next: Option<String>,
    /// Where the run goes when an agent, fetch or extract step fails ("olmazsa"); none ends the run failed.
    #[serde(default)]
    pub on_error: Option<String>,
    /// A fetch step's address: https, with `{{name}}` only after the host.
    #[serde(default)]
    pub url: String,
    /// An extract step's values, one `name=path` a line; the path's keys and list places are joined by dots.
    #[serde(default)]
    pub fields: String,
    /// How long a wait step waits.
    #[serde(default)]
    pub minutes: Option<u32>,
    /// What an approval step asks.
    #[serde(default)]
    pub question: String,
    /// How many days an approval step waits for an answer before the run stops.
    #[serde(default)]
    pub days: Option<u32>,
    /// Where the run goes when an approval is turned down; none stops the run.
    #[serde(default)]
    pub on_reject: Option<String>,
    /// A command step's shell command, up to 4000 characters. `{{name}}` stands for the run's input of that name
    /// and is handed over as an environment variable, never pasted into the command.
    #[serde(default)]
    pub command: String,
    /// How many seconds a command step may run before it is killed, 1 to 600; none is 60.
    #[serde(default)]
    pub timeout_seconds: Option<u32>,
    /// The model an agent step on the routine's own bot runs on; none is the routine's, else the bot's.
    #[serde(default)]
    pub model: Option<String>,
    /// What a wait step waits for besides time; none waits `minutes`. It waits `days` at most, then the run stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<WaitOn>,
    /// Which events a wait step takes, as a trigger's filter reads (`{{name}}` standing for an input): a call's JSON
    /// fields, a mail's `from`, `to`, `subject` and `text`, a reply's `text`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filter: String,
}

/// `POST /api/bots/{bot}/routines`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewRoutine {
    pub name: String,
    pub prompt: String,
    pub schedule: Schedule,
    pub timezone: String,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub steps: Option<Vec<RoutineStep>>,
    #[serde(default)]
    pub settings: Option<RoutineSettings>,
    #[serde(default)]
    pub layout: Option<std::collections::BTreeMap<String, FlowPoint>>,
    #[serde(default)]
    pub notes: Option<Vec<FlowNote>>,
}

/// `PATCH /api/routines/{routine}`: the fields given change.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditRoutine {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub schedule: Option<Schedule>,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub steps: Option<Vec<RoutineStep>>,
    /// All of them at once.
    #[serde(default)]
    pub settings: Option<RoutineSettings>,
    /// Where the flow view's boxes sit, all at once.
    #[serde(default)]
    pub layout: Option<std::collections::BTreeMap<String, FlowPoint>>,
    /// The flow view's notes, all at once.
    #[serde(default)]
    pub notes: Option<Vec<FlowNote>>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    /// It waits at a wait or approval step.
    Waiting,
    Done,
    Failed,
    Stopped,
    /// It did not run at its time (the previous run was still going, the server was off).
    Skipped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One run of a routine, `GET /api/routines/{routine}/runs`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRun {
    pub id: String,
    pub routine: String,
    /// The time it was due, Unix milliseconds; none for a run started by hand.
    #[serde(default)]
    pub slot: Option<i64>,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    pub status: RunStatus,
    /// Why it failed or was skipped.
    #[serde(default)]
    pub reason: Option<String>,
    /// The bot's message the run wrote.
    #[serde(default)]
    pub message: Option<String>,
    /// How an ended run went; none while it runs and for one skipped.
    #[serde(default)]
    pub outcome: Option<RunOutcome>,
    /// Its steps that started, its own prompt first.
    #[serde(default)]
    pub steps: Vec<StepRun>,
    /// While it waits: when a wait ends, or when an approval stops waiting for an answer.
    #[serde(default)]
    pub resume_at: Option<i64>,
    /// The chat it writes in: the bot's main chat or the routine's own.
    #[serde(default)]
    pub chat: Option<String>,
    /// For a skipped one: how many of its times in a row were skipped for the same reason, this line standing for
    /// them all; none for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<u32>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunOutcome {
    /// It ended with something to say.
    Ok,
    /// The bot had nothing worth reporting; the steps after it did not run.
    Quiet,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    Running,
    /// A wait or approval step that has not ended.
    Waiting,
    Done,
    Failed,
    Stopped,
    /// Its condition did not hold, or the run's route went past it.
    Skipped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// How one step of a run went.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StepRun {
    /// 0 is the routine's own prompt; 1 its first step.
    pub position: u32,
    /// The step's id; none for the routine's own prompt.
    #[serde(default)]
    pub step: Option<String>,
    pub status: StepStatus,
    /// What it gave, cut short; its chat has all of it.
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
}

/// `GET /api/routines/{routine}/health`: how its runs of the last 30 days went.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineHealth {
    /// Runs that ran (not skipped).
    pub total: u32,
    pub ok: u32,
    pub quiet: u32,
    pub failed: u32,
    /// Runs skipped at their time.
    pub skipped: u32,
    /// The mean time an ended run took, in milliseconds.
    #[serde(default)]
    pub avg_ms: Option<i64>,
    /// When the oldest ended run started.
    #[serde(default)]
    pub since: Option<i64>,
    /// What the runs' turns cost, in US dollars, as far as it is known.
    #[serde(default)]
    pub cost_usd: f64,
    /// A turn's cost was not known (its model is not on the price list), so the runs cost more than `cost_usd`.
    #[serde(default)]
    pub cost_unknown: bool,
    /// What keeps a trigger of the routine from working now, by code: `email-needs-gmail`, `calendar-needs-google`.
    #[serde(default)]
    pub trigger_problems: Vec<String>,
    /// What its runs show that could be mended or done better, the most pressing first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<HealthFinding>,
}

/// `GET /api/routines/upcoming?days=…`: when the person's routines will run in the days ahead, the soonest first, as
/// their schedules say now (a routine that waits for a page or a mail may skip a time).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingRuns {
    #[serde(default)]
    pub runs: Vec<UpcomingRun>,
    /// The routines that run more often than the list shows; only their first times are in it.
    #[serde(default)]
    pub more: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingRun {
    pub routine: String,
    pub name: String,
    pub bot: String,
    /// Unix milliseconds.
    pub at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRuns {
    pub runs: Vec<RoutineRun>,
}

/// A channel of a chat app a routine's answers go to.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResultPlace {
    /// `slack`, `discord` or `teams`.
    pub app: String,
    /// The channel's id there (Slack `C0123…`, a Discord channel's number, a Teams conversation id).
    pub channel: String,
}

/// The address a calendar app subscribes to, to show the person's coming routine runs: the path on the server, its
/// secret in it standing for the person. None until made.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineFeed {
    pub path: Option<String>,
}

/// One change to who may do what on the server (`GET /api/access-log`, for its managers): who made it, when, on
/// what, and the names of the fields it changed, never their values.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccessChange {
    pub id: i64,
    /// Milliseconds since the epoch.
    pub at: i64,
    /// The person who made it; none for the server itself.
    pub actor: Option<String>,
    pub actor_name: Option<String>,
    /// What changed, as `bot.access`, `bot.sharing`, `person.role`, `person.removed`, `person.invited`,
    /// `invite.revoked`, `person.limits`, `settings.changed`, `connection.added`, `connection.deleted`, and a routine
    /// `routine.created`, `routine.changed`, `routine.paused`, `routine.resumed` or `routine.deleted`; a bot's change
    /// to a routine names the bot and the person it works for.
    pub action: String,
    /// The id of what it changed.
    pub target: String,
    /// What it is called, when it has a name.
    pub name: Option<String>,
    #[serde(default)]
    pub fields: Vec<String>,
}

/// A page of [`AccessChange`]s, newest first; `more` when older ones follow (ask with `before` = the last id).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AccessChanges {
    pub changes: Vec<AccessChange>,
    pub more: bool,
}

/// A step a bot took that changes something, and what let it through or held it. Kept ninety days.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotAction {
    pub id: i64,
    /// Milliseconds since the epoch.
    pub at: i64,
    pub chat: Option<String>,
    /// The tool's name, as the engine gives it (`Bash`, `Edit`, `mcp__github__create_issue`).
    pub tool: String,
    /// What the step was, in a line; none when the engine never said.
    pub what: Option<String>,
    /// `free` (full access, or one of the server's own tools), `rule` (an allow rule), `answer` (a person's yes),
    /// `refused` (a person's no, or nobody answered) or `blocked` (a block rule).
    pub how: String,
    /// The rule that decided it, for `rule` and `blocked`.
    pub rule: Option<String>,
    /// Who said yes or no, for `answer` and `refused`.
    pub by_name: Option<String>,
}

/// A page of [`BotAction`]s, newest first; `more` when older ones follow (ask with `before` = the last id).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotActions {
    pub actions: Vec<BotAction>,
    pub more: bool,
}

/// A yes/no question a bot's owner asks of each conversation a guest has with the bot. With `notify`, a yes tells
/// the owner.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCheck {
    /// Given by the server when empty; kept across edits, so earlier answers still line up.
    #[serde(default)]
    pub id: String,
    pub question: String,
    #[serde(default)]
    pub notify: bool,
}

/// A piece of information to take out of each such conversation (an order number, a phone number).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReviewField {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// What it looks like, for the model; may be empty.
    #[serde(default)]
    pub hint: String,
}

/// `GET`/`PUT /api/bots/{bot}/review`: what the owner asks of the bot's conversations with guests. Empty lists turn
/// the looks off.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotReview {
    #[serde(default)]
    pub checks: Vec<ReviewCheck>,
    #[serde(default)]
    pub fields: Vec<ReviewField>,
}

/// A question's answer in one look: `yes`, `no` or `unclear`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewAnswer {
    pub id: String,
    pub question: String,
    pub notify: bool,
    pub answer: String,
}

/// A field's value in one look; empty when the conversation did not state it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewValue {
    pub id: String,
    pub name: String,
    pub value: String,
}

/// One look at a quiet stretch of a guest's conversation with the bot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationReview {
    pub id: String,
    pub chat: String,
    /// The guest's name.
    pub guest: Option<String>,
    /// The stretch looked at, in milliseconds since the epoch.
    pub from_at: i64,
    pub through_at: i64,
    pub checks: Vec<ReviewAnswer>,
    pub fields: Vec<ReviewValue>,
    /// A question with `notify` was answered yes.
    pub flagged: bool,
    pub created_at: i64,
}

/// `GET /api/bots/{bot}/reviews`: the latest looks, newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConversationReviews {
    pub reviews: Vec<ConversationReview>,
}

/// Something a bot keeps for itself to come back to: at `due_at` it is woken once in the chat it was set in. It is
/// not a routine and does not show among them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowUp {
    pub id: String,
    pub bot: String,
    /// What the bot wrote for itself.
    pub note: String,
    /// When the bot is woken (Unix ms). For a follow-up that watches something, the time it gives up waiting.
    pub due_at: i64,
    pub created_at: i64,
    /// What the follow-up waits for, looked at with no AI; none for one that only waits for its time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<FollowUpWatch>,
}

/// What a follow-up waits for. The server looks at it every so often with no AI, and wakes the bot once when it is
/// seen, or at `due_at` when it never was.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FollowUpWatch {
    pub kind: WatchKind,
    /// The page's address, or the path of the file inside the bot's folder.
    pub target: String,
    /// For a page: words it must hold, or conditions on a JSON answer's fields (`status=done`), one a line. Without
    /// them, any change of the page counts. A file has none: it counts once it is there and not empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
    /// Minutes between two looks.
    pub every_minutes: u32,
    /// When it was last looked at (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<i64>,
    /// Why the last look could not read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
}

/// What a follow-up watches.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WatchKind {
    Page,
    File,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/bots/{bot}/followups`: the bot's open follow-ups, the soonest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FollowUps {
    pub follow_ups: Vec<FollowUp>,
}

/// How a thread stands: `running` while its turn works, then `done` with its answer, `failed` with the reason, or
/// `stopped` when the person stopped it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    Running,
    Done,
    Failed,
    Stopped,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Long work a bot handed to a chat of its own (`thread_start`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub bot: String,
    /// The chat the thread was opened from, where its report goes.
    pub parent: String,
    /// The thread's own chat, which the person may open; none once it was deleted.
    pub chat: Option<String>,
    pub title: String,
    pub task: String,
    pub status: ThreadStatus,
    /// The final answer of a finished thread, or why it ended without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `GET /api/chats/{chat}/threads`: the threads opened from the chat, the oldest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Threads {
    pub threads: Vec<Thread>,
}

/// Where a meeting's minutes are: `writing` while its bot writes them, `ready` once written, `failed` when they
/// could not be (the reason is in `error`; they can be written again).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MeetingStatus {
    Writing,
    Ready,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// Something to do after a meeting, as the minutes name it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActionItem {
    pub text: String,
    /// Who took it on, as the meeting named them; empty when no one did.
    #[serde(default)]
    pub owner: String,
    /// The day it is due, `YYYY-MM-DD`, when the meeting gave one.
    #[serde(default)]
    pub due: Option<String>,
    /// The task on the person's board made from it, once there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// That task's number on the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_number: Option<u32>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MeetingMinutes {
    pub summary: String,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub actions: Vec<ActionItem>,
    /// What was left open for the next time.
    #[serde(default)]
    pub questions: Vec<String>,
}

/// A meeting the person gave a transcript of, and the minutes its bot wrote.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: String,
    pub title: String,
    /// When it took place (Unix ms).
    pub held_at: i64,
    /// The bot that writes the minutes; none once that bot is gone.
    #[serde(default)]
    pub bot: Option<String>,
    /// The chat the minutes are written in.
    #[serde(default)]
    pub chat: Option<String>,
    pub status: MeetingStatus,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub minutes: Option<MeetingMinutes>,
    /// What was said. Left out of lists: only `GET /api/meetings/{id}` carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `GET /api/meetings`: the person's meetings, the latest first, without their transcripts.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Meetings {
    pub meetings: Vec<Meeting>,
}

/// `POST /api/meetings`: the transcript is plain text, or a WebVTT or SRT file's text (its cues are stripped).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewMeeting {
    pub title: String,
    /// When it took place (Unix ms); now when left out.
    #[serde(default)]
    pub held_at: Option<i64>,
    /// The bot that writes the minutes; the person's first usable bot when left out.
    #[serde(default)]
    pub bot: Option<String>,
    pub transcript: String,
}

/// `POST /api/meetings/{id}/tasks`: puts action items of the minutes on the person's board, by their place in
/// the list. None given: every one that is not a task yet.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MeetingTasks {
    #[serde(default)]
    pub actions: Vec<u32>,
}

/// What a table column holds. A `choice` takes one of the column's `options`; a `date` is `YYYY-MM-DD`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ColumnKind {
    Text,
    Number,
    Date,
    Checkbox,
    Choice,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableColumn {
    pub name: String,
    pub kind: ColumnKind,
    /// The choices of a `choice` column; empty for the others.
    #[serde(default)]
    pub options: Vec<String>,
}

/// A table a bot keeps its own data in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotTable {
    pub id: String,
    pub bot: String,
    pub name: String,
    pub columns: Vec<TableColumn>,
    /// How many rows it has.
    pub rows: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// `GET /api/bots/{bot}/tables`: the bot's tables, by name.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotTables {
    pub tables: Vec<BotTable>,
}

/// One row, written for showing: a cell for each of the table's columns in their order. A number is written
/// plainly, a checkbox is `true` or `false`, an empty cell is empty.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableRow {
    pub id: String,
    pub cells: Vec<String>,
}

/// `GET /api/tables/{id}/rows?offset=&limit=&q=`: a page of a table's rows, the newest first; with `q`, of the rows whose
/// cells hold every word of it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableRows {
    pub table: BotTable,
    pub rows: Vec<TableRow>,
    /// With `q=`: how many rows hold every word looked for; the page is of those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<i64>,
}

/// `POST /api/tables/{id}/rows` and `PATCH /api/tables/{id}/rows/{row}`: a row's cells as the person writes them, one
/// for each column in the table's order (`true` or `false` for a checkbox, `YYYY-MM-DD` for a date, one of the options
/// for a choice). An empty one is an empty cell. Each is checked against its column as a bot's are.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RowCells {
    pub cells: Vec<String>,
}

/// The row `POST /api/tables/{id}/rows` added.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RowAdded {
    pub id: String,
}

/// A page a bot made, kept with the data it stores. Each is its person's own: a bot shows it in a chat, and the person
/// (or the bot, when asked) saves it among their apps.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PageApp {
    pub id: String,
    /// The bot that made it; none once that bot is deleted (the app stays).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    pub name: String,
    /// Where the page opens: a path on the server whose secret part stands for the person, for this page only. The
    /// page cannot reach anything else of theirs.
    pub link: String,
    /// When it was saved among the person's apps; none while it is only shown in a chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<i64>,
    /// How many values the page keeps.
    #[serde(default)]
    pub kept: i64,
    pub updated_at: i64,
    /// Its icon on the Apps page, SVG markup its bot drew; none shows its name's first letter on its bot's colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// `GET /api/apps`: the pages the person saved among their apps, the newest change first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PageApps {
    pub apps: Vec<PageApp>,
}

/// `GET /api/today?since=…`: the person's day, from a time the app chooses (its own midnight, since the server may
/// keep another clock), and what waits for them now. Only the person's own chats and routines are counted.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    /// The questions and forms bots wait on in the person's chats, oldest first.
    #[serde(default)]
    pub waiting: Vec<Card>,
    /// The bots that worked since then, the busiest first.
    #[serde(default)]
    pub bots: Vec<BotDay>,
    /// The runs of the person's routines that started since then, newest first.
    #[serde(default)]
    pub runs: Vec<RoutineRun>,
    /// The person's routines, switched on, whose last run failed, whenever it was.
    #[serde(default)]
    pub failing: Vec<String>,
    /// What the person's turns cost since then, in US dollars, as far as it is known.
    #[serde(default)]
    pub cost_usd: f64,
    /// The seven days up to the time asked for and after it.
    #[serde(default)]
    pub week: Week,
    /// The steps of others' bots waiting for the person's second yes, oldest first; only a manager has any.
    #[serde(default)]
    pub second: Vec<SecondYes>,
    /// The person's open promises to others, the soonest due first.
    #[serde(default)]
    pub promises: Vec<Promise>,
    /// How many gaps in their knowledge the person's bots flagged and nobody answered yet.
    #[serde(default)]
    pub open_flags: u32,
    /// Words the person kept sending a bot by hand, which a routine could send for them.
    #[serde(default)]
    pub routine_ideas: Vec<RoutineIdea>,
    /// Who joined the server in the last week, the newest first; only a manager has any.
    #[serde(default)]
    pub arrivals: Vec<Arrival>,
}

/// Words the person does not want a routine for, sent to `POST /api/today/routine-ideas/decline`: the day does not
/// offer them for that bot again.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeclineRoutineIdea {
    pub bot: String,
    pub text: String,
}

/// The same words sent to one bot by hand on several days (`Today.routine_ideas`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoutineIdea {
    pub bot: String,
    /// The chat they were last sent in.
    pub chat: String,
    /// The words as they were last written.
    pub text: String,
    /// On how many days of the last four weeks.
    pub days: u32,
    /// Unix milliseconds.
    pub last_at: i64,
    /// The schedule they kept sending them on, when they kept one: the usual hour and one weekday, working days or
    /// every day, in `timezone`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

/// Someone new to the server (`Today.arrivals`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Arrival {
    pub id: String,
    pub name: String,
    /// When they joined, Unix milliseconds.
    pub at: i64,
}

/// A step of a bot that its owner allowed and that waits for another manager's yes (`GET /api/second-yes`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecondYes {
    pub id: String,
    pub bot: String,
    pub bot_name: String,
    /// The rule of the bot's list that holds it.
    pub rule: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Who gave the first yes.
    pub first_name: String,
    pub asked_at: i64,
}

/// `POST /api/second-yes/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct SecondAnswer {
    pub allow: bool,
}

/// A bot's steps that need two people's yes (`GET /api/bots/{bot}/second-rules`): rules written like the
/// always-ask ones, and the managers who could give the second yes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct SecondRules {
    pub rules: Vec<String>,
    #[serde(default)]
    pub approvers: Vec<Person>,
}

/// `PUT /api/bots/{bot}/second-rules`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct PutSecondRules {
    pub rules: Vec<String>,
}

/// Where a task stands; the board has a column for each but `WontDo`, which folds under `Done`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    InProgress,
    InReview,
    Blocked,
    Done,
    WontDo,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 6] =
        [TaskStatus::Todo, TaskStatus::InProgress, TaskStatus::InReview, TaskStatus::Blocked, TaskStatus::Done, TaskStatus::WontDo];

    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Todo => "todo",
            TaskStatus::InProgress => "in_progress",
            TaskStatus::InReview => "in_review",
            TaskStatus::Blocked => "blocked",
            TaskStatus::Done => "done",
            TaskStatus::WontDo => "wont_do",
            TaskStatus::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> TaskStatus {
        TaskStatus::ALL.into_iter().find(|t| t.as_str() == s).unwrap_or(TaskStatus::Unknown)
    }

    /// A bot given the task works on it only while it is open.
    pub fn open(self) -> bool {
        matches!(self, TaskStatus::Todo | TaskStatus::InProgress)
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Low,
    #[default]
    Normal,
    High,
    Urgent,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl TaskPriority {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskPriority::Low => "low",
            TaskPriority::Normal | TaskPriority::Unknown => "normal",
            TaskPriority::High => "high",
            TaskPriority::Urgent => "urgent",
        }
    }

    pub fn parse(s: &str) -> TaskPriority {
        match s {
            "low" => TaskPriority::Low,
            "high" => TaskPriority::High,
            "urgent" => TaskPriority::Urgent,
            _ => TaskPriority::Normal,
        }
    }
}

/// A task of the person's board (`GET /api/tasks`), with its comments oldest first. Named `BoardTask` in the
/// schema, since Swift's own `Task` runs async work.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BoardTask")]
pub struct Task {
    pub id: String,
    /// Shown as #12; each person's board counts from 1.
    pub number: u32,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    /// The bot it is given to.
    #[serde(default)]
    pub bot: Option<String>,
    /// The chat its bot works on it in, once started.
    #[serde(default)]
    pub chat: Option<String>,
    /// Its place in its column, smallest first.
    pub position: f64,
    #[serde(default)]
    pub labels: Vec<String>,
    /// The bot that opened it; none when the person did.
    #[serde(default)]
    pub created_by_bot: Option<String>,
    #[serde(default)]
    pub comments: Vec<TaskComment>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskComment {
    pub id: String,
    /// The bot that wrote it; none for the person.
    #[serde(default)]
    pub bot: Option<String>,
    pub text: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tasks {
    pub tasks: Vec<Task>,
}

/// `POST /api/tasks`. Given to a bot, the bot starts on it at once.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub labels: Vec<String>,
}

/// `PATCH /api/tasks/{task}`: the fields given change. `bot` empty takes the task from its bot. A bot newly
/// given an open task, or an open task moved into progress, starts on it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditTask {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub status: Option<TaskStatus>,
    #[serde(default)]
    pub priority: Option<TaskPriority>,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    /// Its place in its column; a task moved to another column without one goes to the column's top.
    #[serde(default)]
    pub position: Option<f64>,
}

/// `POST /api/tasks/{task}/comments`. The person's comment on a task given to a bot sends the bot back to it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewTaskComment {
    pub text: String,
}

/// `GET /api/catalog`: the ready-made bots and the skills any bot can take, in the language the app asks in.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    /// The ready-made bots shown first.
    #[serde(default)]
    pub featured: Vec<String>,
    #[serde(default)]
    pub starter_groups: Vec<CatalogGroup>,
    #[serde(default)]
    pub starters: Vec<Starter>,
    #[serde(default)]
    pub skill_groups: Vec<CatalogGroup>,
    #[serde(default)]
    pub skills: Vec<CatalogSkill>,
}

/// A heading of the catalog and what is under it, by id (a starter's) or name (a skill's).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogGroup {
    pub key: String,
    pub name: String,
    pub items: Vec<String>,
}

/// A ready-made bot: its words, the catalog skills it takes and the routines it brings, which are made switched
/// off so nothing runs before the person has looked.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Starter {
    pub id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    /// It reads the chats of its person's other bots, to lead them.
    #[serde(default)]
    pub manager: bool,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub routines: Vec<StarterRoutine>,
    /// The connection catalog's services it works best with, most useful first; never connected for the person,
    /// since each asks for their own account.
    #[serde(default)]
    pub apps: Vec<String>,    /// The face (`object:<shape>`) and colour (`#rrggbb`) the bot made from it starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The bot made from it has a browser of its own, for a job done on websites.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StarterRoutine {
    pub name: String,
    pub prompt: String,
    pub schedule: Schedule,
}

/// A skill of the catalog; `name` is the folder it is written to and the name the bot knows it by.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSkill {
    pub name: String,
    pub title: String,
    pub description: String,
    pub body: String,
}

/// `POST /api/catalog/starters/{starter}`: makes the person a bot from a ready-made one.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AddStarter {
    #[serde(default)]
    pub group: Option<String>,
    /// The IANA time zone its routines run in; the server's own when none.
    #[serde(default)]
    pub timezone: Option<String>,
}

/// What one bot did in the person's chats since the time asked for: the turns that ended, and how many of them failed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotDay {
    pub bot: String,
    pub turns: u32,
    pub failed: u32,
    /// What those turns cost, in US dollars, as far as it is known.
    #[serde(default)]
    pub cost_usd: f64,
}

/// The person's last seven days, today among them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Week {
    pub turns: u32,
    pub runs_done: u32,
    pub runs_failed: u32,
    pub cost_usd: f64,
    /// Questions and forms of bots the person answered.
    #[serde(default)]
    pub cards_answered: u32,
    /// Meetings whose minutes were written.
    #[serde(default)]
    pub minutes: u32,
    /// Mails that came to the person's bots' own addresses.
    #[serde(default)]
    pub mails_received: u32,
}

/// `GET /api/search?q=…&limit=…`: messages holding every word looked for, best match first, from the chats the
/// person can see (their own and the group chats they are in). A word also finds the longer words it begins; letters
/// are matched without case or diacritics, and every Turkish i matches every other.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MessageHits {
    #[serde(default)]
    pub hits: Vec<MessageHit>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MessageHit {
    pub chat: String,
    pub message: String,
    /// `person` or `bot`, as in the message's author.
    pub author_kind: String,
    /// A piece of the message on one line around the first word found, with "…" where text was left out.
    pub snippet: String,
    /// The first words found as the message writes them (`arız` for `ariz` in `arızası`), to light in the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<String>,
    /// Unix milliseconds.
    pub created_at: i64,
    /// A file sent with the message whose name holds the words, by its id; `snippet` is then its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// `GET /api/usage?days=7|30|90&bot=…`: what turns used and cost. The owner and the admins see the whole server
/// (`everyone`); anyone else sees the turns that worked for them. Amounts are US dollars as the engines report them
/// or, when an engine does not, from the price list; with a subscription that is an estimate, not a bill.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub days: u32,
    /// The IANA time zone the days, today and this month are counted in.
    pub timezone: String,
    pub everyone: bool,
    pub total: UsageTotal,
    /// The costliest first.
    #[serde(default)]
    pub bots: Vec<BotUsage>,
    #[serde(default)]
    pub models: Vec<ModelUse>,
    /// One per day, the oldest first, quiet days too.
    #[serde(default)]
    pub daily: Vec<DayUsage>,
    /// What each person spent this month and their limit; only for `everyone`.
    #[serde(default)]
    pub people: Vec<PersonUsage>,
    /// Today and this month, with the server's limits for `everyone` and the person's own otherwise.
    pub today: Spend,
    pub month: Spend,
    /// The skills the bots loaded, the most loaded first.
    #[serde(default)]
    pub skills: Vec<SkillUse>,
    /// What each routine's runs in these days cost, the costliest first.
    #[serde(default)]
    pub routines: Vec<RoutineUsage>,
}

/// `GET /api/mail-relay`: the server's mail relay, the domain bots' addresses are under, and the names given.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailRelay {
    /// Empty when bots have no addresses.
    pub domain: String,
    /// Whether the relay has a secret; it is shown only when made.
    pub has_secret: bool,
    #[serde(default)]
    pub names: Vec<MailName>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailName {
    pub name: String,
    pub bot: String,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetMailDomain {
    pub domain: String,
}

/// A new secret for the mail relay, and the path on this server it posts each message to (`?to=<recipient>`, with
/// `Authorization: Bearer <secret>`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MailSecret {
    pub secret: String,
    pub path: String,
}

/// A bot's mail address and how much of its mail is unread.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotMailbox {
    /// The name before the `@`; none when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The server's mail domain; none when bots have no addresses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// The whole address, when both are set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub unread: u32,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClaimMailName {
    /// Empty gives the address up.
    pub name: String,
}

/// What one routine's runs cost in a usage report's days.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoutineUsage {
    pub routine: String,
    pub name: String,
    pub bot: String,
    /// Runs that started; skipped times are not counted.
    pub runs: u32,
    pub cost_usd: f64,
    /// Turns of its runs whose cost no one knew.
    pub unpriced: u32,
}

/// How often a skill was loaded in a usage report's days, and what its instructions are thought to have taken.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillUse {
    pub skill: String,
    pub loads: u32,
    /// Its `SKILL.md`'s size over four, for each load whose file was found.
    pub tokens: u64,
    /// How many bots loaded it.
    pub bots: u32,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotal {
    pub cost_usd: f64,
    pub turns: u32,
    /// Turns whose cost is not known: an engine that does not price, a model no list has, a turn cut short.
    pub unpriced: u32,
    /// Those of them whose agent said nothing of the tokens it used, so no price could ever be put on them.
    #[serde(default)]
    pub no_tokens: u32,
    pub tokens: Tokens,
}

/// Input counts only what the prompt cache did not hold.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotUsage {
    pub bot: String,
    pub cost_usd: f64,
    pub turns: u32,
    pub unpriced: u32,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelUse {
    pub engine: String,
    pub model: String,
    pub cost_usd: f64,
    pub turns: u32,
    pub unpriced: u32,
    pub tokens: Tokens,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DayUsage {
    /// `YYYY-MM-DD` in the report's time zone.
    pub date: String,
    pub cost_usd: f64,
    pub turns: u32,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PersonUsage {
    pub person: String,
    pub month_usd: f64,
    #[serde(default)]
    pub monthly_limit_usd: Option<f64>,
}

/// What was spent in a period, and the limit on it if there is one.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Spend {
    pub cost_usd: f64,
    #[serde(default)]
    pub limit_usd: Option<f64>,
}

/// `GET /api/settings`: the server's own settings. Changed by the owner and the admins.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerSettings {
    /// The IANA time zone spending is counted in; the server's own clock's when not set.
    pub timezone: String,
    #[serde(default)]
    pub daily_limit_usd: Option<f64>,
    #[serde(default)]
    pub monthly_limit_usd: Option<f64>,
    /// `provider/model` (as a codezal bot's model is written) that answers a turn when a bot's own account or model
    /// cannot, on the bot owner's key for that provider; empty for none.
    #[serde(default)]
    pub fallback_model: String,
    /// The Claude model (`fable`, `opus` or `sonnet`) Claude bots may consult mid-turn when their own model is of
    /// another family; empty for none. Its use is billed at its own rates.
    #[serde(default)]
    pub claude_advisor_model: String,
    /// `provider/model` that codezal bots may ask through the `advisor` tool, on the bot owner's key for that
    /// provider; empty for none. Its use is billed at its own rates.
    #[serde(default)]
    pub codezal_advisor_model: String,
    /// The engine a bot made without one starts on (`claude`, `codex`, `codezal` or another coding agent); empty
    /// is the server's own default.
    #[serde(default)]
    pub new_bot_engine: String,
    /// The model such a bot starts with, written as a bot's model is for that engine; empty is the engine's default.
    #[serde(default)]
    pub new_bot_model: String,
}

/// `PATCH /api/settings`: only what is given changes. A limit of 0 removes it; an empty time zone goes back to the
/// server's clock's.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditServerSettings {
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub daily_limit_usd: Option<f64>,
    #[serde(default)]
    pub monthly_limit_usd: Option<f64>,
    /// Empty removes the fallback model.
    #[serde(default)]
    pub fallback_model: Option<String>,
    /// Empty removes the Claude advisor.
    #[serde(default)]
    pub claude_advisor_model: Option<String>,
    /// Empty removes the codezal advisor.
    #[serde(default)]
    pub codezal_advisor_model: Option<String>,
    /// Empty goes back to the server's own default engine, and its model to that engine's default.
    #[serde(default)]
    pub new_bot_engine: Option<String>,
    #[serde(default)]
    pub new_bot_model: Option<String>,
}

/// `GET /api/bots/{bot}/limits` and `GET /api/people/{person}/limits`: the limits and what was spent against
/// them. A person has only a monthly limit, and the owner none.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub today: Spend,
    pub month: Spend,
    /// A bot's limit on one turn, in US dollars; a turn that passes it stops. Kept only to engines that tell what a
    /// turn spends as it goes (Claude).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_limit_usd: Option<f64>,
}

/// `PUT /api/bots/{bot}/limits` and `PUT /api/people/{person}/limits`: the limits at once; none or 0 is no limit. A
/// person has no turn limit.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetLimits {
    #[serde(default)]
    pub daily_limit_usd: Option<f64>,
    #[serde(default)]
    pub monthly_limit_usd: Option<f64>,
    #[serde(default)]
    pub turn_limit_usd: Option<f64>,
}

/// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/telegram`: the Telegram bot a bot answers through. The token
/// is never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TelegramLink {
    /// The Telegram bot's user name, without `@`.
    pub username: String,
    /// The Telegram bot's display name.
    pub name: String,
    /// Opening this in Telegram and pressing Start pairs the account that does it; single-use, until `pair_until`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_link: Option<String>,
    /// Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_until: Option<i64>,
    /// The paired Telegram account's name; none until one is paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<String>,
    /// The chat the paired account writes into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Why the link stopped listening, in English; none while it works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `PUT /api/bots/{bot}/telegram`: connects the bot to the Telegram bot of this token (BotFather's), replacing any.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectTelegram {
    /// The token, or text holding it.
    pub token: String,
}

/// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/chat-apps/{kind}` (`slack`, `discord` or `teams`): the Slack
/// app, Discord bot or Azure bot a bot answers through. The tokens are never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatAppLink {
    /// The app's bot user name.
    pub name: String,
    /// Sending `pair <code>` to the app in a direct message pairs the account that does it; single-use, until
    /// `pair_until`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_code: Option<String>,
    /// Unix milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair_until: Option<i64>,
    /// The paired account's name; none until one is paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired: Option<String>,
    /// The chat the paired account writes into.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Why the link stopped listening, in English; none while it works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Teams only: the messaging endpoint to give the Azure bot. A full address when the server knows the one it is
    /// reached at from outside, else only the path, to which that address is put in front.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

/// `PUT /api/bots/{bot}/chat-apps/{kind}`: connects the bot to the app of these tokens, replacing any.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectChatApp {
    /// Slack's bot token (`xoxb-`), Discord's bot token, or the Azure bot's client secret; or text holding it.
    pub token: String,
    /// Slack's app-level token (`xapp-`) that opens Socket Mode; not for Discord or Teams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_token: Option<String>,
    /// Teams only: the Azure bot's Microsoft App ID (a GUID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Teams only: the Azure tenant of a single-tenant bot; none for a multi-tenant one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant: Option<String>,
}

/// How a connection signs in to its server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAuth {
    /// Nothing, or only the headers given.
    #[default]
    None,
    /// A token sent as `Authorization: Bearer`.
    Token,
    /// An OAuth sign-in in the browser.
    Oauth,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    Connected,
    /// Waits for a sign-in, or the sign-in ended.
    #[default]
    SignedOut,
    /// The server cannot be used; `error` says why.
    Error,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A tool of a connection, as its server lists it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Bots see only the tools that are on.
    pub enabled: bool,
    /// Run by this server rather than by the connection's (Gmail's sending, files and settings); one that sends or
    /// changes a setting asks the person first on a card.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub here: bool,
    /// It only reads, as the service says or its name does: a routine may call it on its own to watch for a change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads: bool,
}

/// `GET /api/connections`: a person's connection to a remote MCP server. Its secrets are never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    /// The bots' name for it: its tools are `mcp__<slug>__<tool>`.
    pub slug: String,
    pub name: String,
    /// The catalog entry it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    pub url: String,
    pub auth: ConnectionAuth,
    pub status: ConnectionStatus,
    /// Why it is not connected, in English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub tools: Vec<ConnectionTool>,
    /// Every bot of the person sees it; otherwise only `bots`.
    pub all_bots: bool,
    #[serde(default)]
    pub bots: Vec<String>,
    /// Whether a token, headers or an own OAuth app are kept (never their values).
    #[serde(default)]
    pub has_token: bool,
    #[serde(default)]
    pub header_names: Vec<String>,
    #[serde(default)]
    pub own_client: bool,
    /// The connection trusts an authority certificate of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_ca: bool,
    /// Unix milliseconds.
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    pub connections: Vec<Connection>,
    /// Where an OAuth sign-in comes back to, for registering an own app.
    pub redirect_url: String,
    pub catalog: Vec<CatalogConnection>,
}

/// A service a connection can be made to by name.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CatalogConnection {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The person gives their own OAuth app's client id and secret (the service registers none).
    pub needs_client: bool,
    /// Where to make that app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_help: Option<String>,
    /// The MCP server's address.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub auth: ConnectionAuth,
    /// The kind of work it is for (`projects`, `docs`, `messaging`…), which the app groups it under.
    #[serde(default)]
    pub category: String,
    /// Shown first, among the suggested.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub featured: bool,
    /// Where to make the token, for a service signed in to with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_help: Option<String>,
    /// Services of one provider that sign in through the same registered app (`google`): an app already given for
    /// one is used for the others, so it is entered once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// The person's own app may have no secret.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret_optional: bool,    /// A few things to ask a bot once it is connected, in the app's language.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<String>,
}

/// A request header sent to a connection's server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RequestHeader {
    pub name: String,
    pub value: String,
}

/// `POST /api/connections`: a connection to a server's address, or to a catalog entry.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewConnection {
    /// The catalog entry; `url` and `auth` then come from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub auth: ConnectionAuth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<RequestHeader>,
    /// An own OAuth app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// The certificate (PEM) of the authority that signed the server's own, for a server inside a company whose
    /// certificate no public authority signed. Trusted for this connection only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_certificate: Option<String>,
}

/// `PATCH /api/connections/{id}`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditConnection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_bots: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bots: Option<Vec<String>>,
    /// Tools turned on or off, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSwitch>,
    /// A new token (for `token` auth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// A new authority certificate (PEM) for this connection; empty takes it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_certificate: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolSwitch {
    pub name: String,
    pub enabled: bool,
}

/// `POST /api/connections/{id}/signin`: the address to open in the browser.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SignInUrl {
    pub url: String,
}

/// How a vault key is put into a request.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeyPlacement {
    /// `Authorization: Bearer <key>`.
    #[default]
    Bearer,
    /// In the header named `param`.
    Header,
    /// In the query parameter named `param`.
    Query,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/vault/keys`: an API key a person keeps; its value is never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultKey {
    pub id: String,
    /// What bots call it.
    pub name: String,
    /// The only origin it is sent to, like `https://api.example.com`.
    pub origin: String,
    pub placement: KeyPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
    /// A trap key: it guards nothing, and a bot that uses it, or reaches its origin, is stopped.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trap: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultKeys {
    pub keys: Vec<VaultKey>,
}

/// `POST /api/vault/keys`: keeps a key, in place of one of the same name. An empty `secret` keeps the value of the
/// key of that name when its origin stays the same.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewVaultKey {
    pub name: String,
    pub origin: String,
    #[serde(default)]
    pub placement: KeyPlacement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    /// Empty for a trap key: the server makes one up.
    pub secret: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A key that guards nothing, shown to bots like the others (`VaultKey::trap`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trap: bool,
}

/// `GET /api/vault/logins`: a person's sign-in to a website; its password and authenticator secret are never sent
/// back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultLogin {
    pub id: String,
    /// The site, like `example.com`; its subdomains share the login.
    pub site: String,
    pub username: String,
    /// Whether it keeps an authenticator secret, from which `browser_code` makes the site's six-digit codes.
    pub has_totp: bool,
    /// When to use it, in the person's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<i64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultLogins {
    pub logins: Vec<VaultLogin>,
}

/// `POST /api/vault/logins`: keeps a sign-in, in place of the one for the same site and username.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewVaultLogin {
    /// An address or a host; the site is taken from it.
    pub site: String,
    pub username: String,
    /// Needed for a new login; left out, the one kept goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// The authenticator secret (base32) or its `otpauth://` link; left out, the one kept goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totp: Option<String>,
    /// Takes the authenticator secret away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_totp: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `PUT /api/import/leafbot/file`: a backup of the earlier Leaf Bot app, kept for the import that names it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LeafbotUpload {
    pub upload: String,
}

/// `POST /api/import/leafbot`: imports the backup sent before, opened with its password.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StartLeafbotImport {
    pub upload: String,
    pub password: String,
}

/// Where the server's import of a Leaf Bot backup is.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum LeafbotImportState {
    /// None has run since the server started.
    #[default]
    Idle,
    Running,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/import/leafbot`: the last import, with what it did once it is done, in the language asked for.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LeafbotImport {
    pub state: LeafbotImportState,
    #[serde(default)]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Which notices a phone gets.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum PushLevel {
    /// Answers, waiting cards and failed work.
    #[default]
    All,
    /// Only what waits for the person: cards, and work that failed.
    NeedsYou,
    Off,
}

/// `PUT /api/push/device`: this phone, for notices. `sealKey` is 32 random bytes (base64url) the phone made for
/// this server: the server seals each notice's words with it, so the relay that carries them to Apple cannot read
/// them, and the phone opens them.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PushRegister {
    /// The APNs device token, hex.
    pub token: String,
    pub seal_key: String,
    /// None keeps the level the person chose for this phone before; the phone registers again on every start.
    #[serde(default)]
    pub level: Option<PushLevel>,
    /// The phone's name, to tell it from the person's other phones.
    #[serde(default)]
    pub name: Option<String>,
    /// The phone's language for the relay's own words (`tr`, `en`).
    #[serde(default)]
    pub lang: Option<String>,
}

/// A phone that gets the person's notices.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PushDevice {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub level: PushLevel,
    pub created_at: i64,
}

/// A bot whose answers send no notices, until `until` (unix milliseconds) or for good. Its cards still do.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PushMute {
    pub bot: String,
    #[serde(default)]
    pub until: Option<i64>,
}

/// `GET /api/push`: the person's phones and muted bots, and whether the server can send at all (`available`:
/// linked to an account service whose relay holds Apple's key; `reason` says why not).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PushDevices {
    pub available: bool,
    #[serde(default)]
    pub reason: Option<String>,
    pub devices: Vec<PushDevice>,
    #[serde(default)]
    pub mutes: Vec<PushMute>,
}

/// `PATCH /api/push/devices/{id}`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EditPushDevice {
    pub level: PushLevel,
}

/// `PUT /api/chats/{chat}/activity`: the phone started a Live Activity for the chat's work and gives its push token,
/// so the server moves it on while the phone is closed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityStart {
    pub token: String,
    /// When the work began, unix milliseconds.
    pub since: i64,
}

/// `pushing` is false when the server cannot move the activity on (no relay); the phone ends it itself then.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityStarted {
    pub pushing: bool,
}
