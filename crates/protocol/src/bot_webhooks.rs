//! A bot's web addresses for calls from other services: as many as it needs, each with its own secret, filter and
//! history. A call starts a run of the routine its address belongs to.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `GET /api/bots/{bot}/webhooks`.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotWebhooks {
    pub webhooks: Vec<BotWebhook>,
}

/// One address, without its secret part or the secret its sender signs with: those are shown once.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct BotWebhook {
    pub id: String,
    pub label: String,
    /// The routine a call runs, and its name.
    pub routine: String,
    pub routine_name: String,
    /// Whether a call must be signed. An unsigned address runs for anyone who knows it.
    pub signed: bool,
    /// Which calls run the routine, as [`RoutineSettings::hook_filter`](crate::RoutineSettings) reads; all without one.
    #[serde(default)]
    pub filter: Option<String>,
    pub enabled: bool,
    pub created_at: i64,
    /// The last call it got and what came of it.
    #[serde(default)]
    pub last_call: Option<WebhookCall>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WebhookOutcome {
    /// It started a run, or took a waiting one on.
    #[default]
    Ran,
    /// It waits in line for the routine's run that goes now, or repeats an alert already reported.
    Waiting,
    /// The address's filter turned it away.
    Filtered,
    /// The same delivery came before.
    Repeated,
    /// The sender only checked that the address is there.
    Ping,
    /// Its signature did not hold.
    BadSignature,
    /// The routine, its bot or the address was off, or the routine's line was full.
    Refused,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// One call an address got; never what it said.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WebhookCall {
    pub at: i64,
    pub outcome: WebhookOutcome,
    /// The kind of event its sender named, like `pull_request`.
    #[serde(default)]
    pub event: Option<String>,
    /// The run it started.
    #[serde(default)]
    pub run: Option<String>,
}

/// `GET /api/bots/{bot}/webhooks/{webhook}/calls`: the newest first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WebhookCalls {
    pub calls: Vec<WebhookCall>,
}

/// `POST /api/bots/{bot}/webhooks`. It feeds the routine named, or with `prompt` a new one that only its calls start.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewBotWebhook {
    pub label: String,
    #[serde(default)]
    pub routine: Option<String>,
    /// What the bot is to do with each call, for a routine of its own.
    #[serde(default)]
    pub prompt: Option<String>,
    /// The new routine's time zone.
    #[serde(default)]
    pub timezone: Option<String>,
    /// The secret the sender gave (Stripe and others make their own); without one the server makes it.
    #[serde(default)]
    pub secret: Option<String>,
    /// Takes calls without a signature: said on purpose, never by leaving the secret out.
    #[serde(default)]
    pub unsigned: bool,
    #[serde(default)]
    pub filter: Option<String>,
}

/// `PATCH /api/bots/{bot}/webhooks/{webhook}`: the fields given change; an empty filter takes it away.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditBotWebhook {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub routine: Option<String>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    /// The secret the sender signs with from now on, as the sender gave it.
    #[serde(default)]
    pub secret: Option<String>,
}

/// `POST /api/bots/{bot}/webhooks/{webhook}/renew`: a new address, or with `secret` a new secret; the one before stops
/// at once.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RenewBotWebhook {
    #[serde(default)]
    pub secret: bool,
}

/// `GET /api/bots/{bot}/webhooks/{webhook}/try`: an example call its filter lets through, to begin with; and
/// `POST` to the same: what the address would do with this call. Nothing is changed by one, and it is no call of the
/// address's history.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TryBotWebhook {
    /// What the call says, as its sender would write it.
    pub body: String,
    /// The kind of event, where the sender names it in a header rather than in the body (GitHub, GitLab, Shopify,
    /// Sentry).
    #[serde(default)]
    pub event: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TriedBotWebhook {
    /// Whether the address's filter lets the call through.
    pub passes: bool,
    /// The rehearsal it started: the routine with these words, each step that would change something only written down.
    /// None for a call that was turned away, or that the routine only posts in its chat.
    #[serde(default)]
    pub trial: Option<crate::RoutineTrial>,
}

/// What is shown once, when an address is made or renewed.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MadeBotWebhook {
    pub webhook: BotWebhook,
    /// The path under the server's address calls go to; none when only the secret is new.
    #[serde(default)]
    pub path: Option<String>,
    /// The secret the server made, for the sender to sign with.
    #[serde(default)]
    pub secret: Option<String>,
}
