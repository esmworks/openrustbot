//! What the bots did and cost: a day, a week, usage over a period, and the limits on spending.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    /// What the plans were worth this month; only for `everyone`.
    #[serde(default)]
    pub plans: Option<PlanValue>,
}

/// What the work done on the plans people pay by the month (Claude, ChatGPT and the like) was worth this month.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlanValue {
    /// What it would have cost at API prices, in US dollars.
    pub month_usd: f64,
    /// What the plans cost a month together, once someone said it.
    #[serde(default)]
    pub fee_usd: Option<f64>,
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
