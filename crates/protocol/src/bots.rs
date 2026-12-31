//! A bot as its owner and the people it is shared with see it: its settings, who may use it, and where it sits in the
//! sidebar.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::{Chat, SpaceKind};
#[cfg(doc)]
use crate::{BrowserProfile, EFFORTS, OWN_BROWSER_PROFILE, SHARED_BROWSER_PROFILE, spaces};

/// The most of a plan a bot may leave unused before it moves to a backup account, in percent.
pub const BACKUP_AT_LEFT_MAX: u8 = 50;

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
    /// `ask` when the bot asks its person before a step (an approval card), `auto` when its approval model decides
    /// first and asks only when in doubt, `plan` when it shows a plan first; none when it has full access.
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
    /// How much of its account's plan is left, in percent, when the bot moves to the next of its backup accounts,
    /// rather than waiting for the limit to stop it; none to move only at the limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_at_left: Option<u8>,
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
    /// The person's assistant, the one bot everyone has: it is not archived, shared or put in a folder, and stays
    /// among the pinned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub assistant: bool,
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

/// `POST /api/bots/{bot}/instructions/decline`: turns the document's waiting text down. `expected` is the text the
/// person saw; one that changed since is not turned down, as it would then never be asked about.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeclineInstructions {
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
    /// Sharing the bot for the first time also opens the person's main chat with it to those it is shared with. Said
    /// by a client that tells the person so; an older one does not, and the chat stays closed until they are asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub together: bool,
}

/// `POST /api/bots/{bot}/guests`: shares the bot, to talk with, with whoever has the address. Someone who is not on the
/// server is sent an invite and comes in as a guest.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InviteGuest {
    pub email: String,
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
    /// `full` (the default), `ask`, `auto` or `plan`: whether a step the agent wants leave for waits for its person's
    /// answer on a card, is first put to the approval model (`auto`), or only the plan is asked about. The owner's
    /// alone.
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
    /// How much of its account's plan is left, in percent, when the bot moves to a backup account
    /// ([`BACKUP_AT_LEFT_MAX`] at most); 0 to move only at the limit. The owner's alone.
    #[serde(default)]
    pub backup_at_left: Option<u8>,
    /// Moves the bot's browser to another profile: [`SHARED_BROWSER_PROFILE`], [`OWN_BROWSER_PROFILE`] or one of the
    /// owner's profiles by id. Its browser closes, so no page keeps the sign-ins of the profile it left. The owner's
    /// alone.
    #[serde(default)]
    pub browser_profile: Option<String>,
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
