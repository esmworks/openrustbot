//! What of the server's own running a bot may see and do for the manager who has it.

use crate::BotAction;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One part of looking after the server. The list is closed: what is not on it no bot is given.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AdminRight {
    /// Read the server's check of itself and the problems it kept.
    Health,
    /// Repair what that check found and take a problem as dealt with; each asks on a card.
    Repair,
    /// Read what everyone's bots used and cost.
    Usage,
    /// Read who is on the server and who changed who may do what.
    People,
    /// Change a person's monthly spending limit; each asks on a card.
    Limits,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl AdminRight {
    pub const ALL: [AdminRight; 5] = [Self::Health, Self::Usage, Self::People, Self::Repair, Self::Limits];
}

/// For how many days a grant may stand, besides until it is taken back.
pub const ADMIN_DAYS: [u32; 4] = [1, 7, 30, 90];

/// `GET /api/bots/{bot}/server-admin`, for the bot's owner.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotAdmin {
    /// Whether they may give rights: they look after the server, and the server has the feature on.
    pub offered: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rights: Vec<AdminRight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<i64>,
    /// When the rights end by themselves; none stands until they are taken back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_at: Option<i64>,
    /// What the bot last did with them, newest first. `what` starts with the operation's name, then what it was given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<BotAction>,
}

/// `PUT /api/bots/{bot}/server-admin`: the whole grant, in place of the one before. No rights takes it back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetBotAdmin {
    pub rights: Vec<AdminRight>,
    /// One of [`ADMIN_DAYS`], counted from now, or 0 for until it is taken back. None leaves the end there is, or for a
    /// new grant gives it none.
    #[serde(default)]
    pub days: Option<u32>,
}
