//! A chat and its messages: what a message holds, sending one, and what is done to messages afterwards.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::{Person, ProofGoal, ProofItem, ThreadStatus};
#[cfg(doc)]
use crate::proof;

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
    /// Where a message saved while the turn ran stands in it, by its id: the parts before were there when it came, the
    /// parts after came later. A client draws the message at that place; one it does not have changes nothing.
    #[serde(rename = "message")]
    Message { id: String },
    /// Short answers the bot offers under its reply (`quick_replies`): while its message is the chat's last, each is
    /// a button that sends those words as the person's next message.
    #[serde(rename = "replies")]
    Replies { options: Vec<String> },
    /// What the turn did, as the server saw it ([`proof`]), shown as one quiet line under the answer; other bots and
    /// search do not read it. `more` counts what did not fit.
    #[serde(rename = "proof")]
    Proof {
        items: Vec<ProofItem>,
        #[serde(default)]
        more: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        goal: Option<ProofGoal>,
    },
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
    /// Whether those the bot is shared with read and write here too. None while the owner has not said, as for the
    /// chat of a bot shared before there was a choice: their client asks them once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<bool>,
    /// For such a shared chat: the person whose chat it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// Those the bot is shared with, by id, `*` for everyone on the server: who reads the chat beside its owner when it
    /// is `together`, and who would when the owner has not said. Empty for a chat it does not concern.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readers: Vec<String>,
}

/// Work a bot left running after its turn: a command, or a sub-agent. `POST /api/chats/{chat}/background/{id}/stop`
/// ends it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundWork {
    pub id: String,
    /// What it does, in the bot's words; empty when it did not say.
    pub what: String,
    /// When it began, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// A person's message its bot has yet to read. `POST /api/messages/{id}/now` stops the running turn for it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WaitingMessage {
    pub id: String,
    /// The running turn reads it once the step it is on ends, so it can no longer be taken back or written again. A
    /// message without this waits for a turn of its own.
    #[serde(default)]
    pub in_turn: bool,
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
    /// The connections of the owner's its bots may use while others are in it; everyone in the chat sees which.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<GroupConnection>,
    /// What the chat is about, in its owner's words, which every bot of the chat reads with each message. Everyone in
    /// the chat sees it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// Whom a message that names no bot is offered to; every bot when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<GroupRoute>,
}

/// How a group chat's message that names no bot, asks not everyone and replies to no bot finds who is offered it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroupRouting {
    /// Every bot is, in turn.
    #[default]
    All,
    /// The bots whose labels stand in it, else the lead.
    Rules,
    /// As `Rules`, but a small model chooses before it falls to the lead.
    Model,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl GroupRouting {
    pub fn as_str(self) -> &'static str {
        match self {
            GroupRouting::All => "all",
            GroupRouting::Rules => "rules",
            GroupRouting::Model => "model",
            GroupRouting::Unknown => "unknown",
        }
    }
}

/// `PUT /api/chats/{chat}/routing` (the chat's owner): whom a message that names no bot is offered to.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GroupRoute {
    #[serde(default)]
    pub routing: GroupRouting,
    /// How many bots are offered one message at most.
    #[serde(default = "two")]
    pub max_candidates: u32,
    /// The bot that answers when nobody else is chosen; the last of the chat when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
}

fn two() -> u32 {
    2
}

impl Default for GroupRoute {
    fn default() -> Self {
        GroupRoute { routing: GroupRouting::All, max_candidates: two(), lead: None }
    }
}

/// A connection open to a group chat, as much of it as the chat's members may see.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupConnection {
    pub id: String,
    pub name: String,
    /// The catalog entry it was made from (`gmail`), for its logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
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

/// `PUT /api/chats/{chat}/connections` (the chat's owner): which of their connections the chat's bots may use while
/// others are in it, as the whole list. Not a part of [`SetGroupMembers`], where a client that does not know it would
/// close them all.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetGroupConnections {
    pub connections: Vec<String>,
}

/// `PUT /api/chats/{chat}/brief` (the chat's owner): what the chat is about, for every bot in it; empty to take it
/// away.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetGroupBrief {
    pub brief: String,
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
    /// The chat the app shows beside the one written in: the bot is shown its latest messages, so a side question can
    /// be about it. Only a chat of the sender's own, not a group's or a guest's, is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<String>,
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

/// `PUT /api/chats/{chat}/read`: the person has read the chat up to `at`, the `created_at` of the last message they saw.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReadChat {
    pub at: i64,
}

/// How far a person has read a chat, on whichever of their devices.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ChatRead {
    pub chat: String,
    /// What was written up to this time is read.
    pub at: i64,
}

/// `PUT /api/chats/{chat}/together`: opens the person's chat with a bot of theirs to those the bot is shared with, or
/// keeps it to the person.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetTogether {
    pub together: bool,
}

/// `POST /api/chats/{chat}/typing`: the person writes in a chat others read too (sent at most every three seconds while
/// they do), or stopped without sending. What they write is not sent.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SetTyping {
    pub on: bool,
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

/// Answer to `POST /api/files?name=<name>` (the body is the file, its type in `Content-Type`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

/// Body of `POST /api/files/{file}/cells`: cells of a workbook to change. The answer is a new file ([`FileInfo`]) with
/// the change; the one named stays as it was.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SheetEdit {
    /// The sheet's name.
    pub sheet: String,
    /// What each cell holds, by its name (`B4`): text, a number, true or false, a formula as `=…`, or null to empty it.
    pub cells: std::collections::BTreeMap<String, serde_json::Value>,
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
