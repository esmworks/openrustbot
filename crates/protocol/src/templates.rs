//! A team as a file: bots, the tasks and routines they start with and the rules they work by, made together. It names
//! its parts by keys of its own and never by an id, so the same file makes the same team on another server. What
//! belongs to one server or one person has no field here: accounts, connections, keys, folders, people and rights.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Bot, DelegateWay, EscalateOn, Missed, Routine, RoutineInput, RoutineStep, Schedule, Task, TaskPriority};

/// The version of the shape below, written into every template.
pub const TEMPLATE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TeamTemplate {
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The sidebar group its bots are put in; none leaves them outside one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    /// What is asked before it is made; `<<key>>` in its texts stands for the answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<TemplateParam>,
    pub agents: Vec<TemplateAgent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<TemplateTask>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routines: Vec<TemplateRoutine>,
    /// Services of the connection catalog the team works best with, by id. Only named: each asks for the person's own
    /// account, so none is connected for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateParam {
    /// Lowercase letters, digits and `_`.
    pub key: String,
    /// What is asked, in words.
    pub label: String,
    /// Used when the answer is left empty; with none, an answer is needed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default: String,
}

/// One bot of the team.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAgent {
    pub key: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Has a browser of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    /// Skills of the catalog, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Skills written out here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_skills: Vec<TemplateSkill>,
    /// The agent it runs on; none, or one the server does not have, is the server's choice for new bots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "TemplateGates::is_empty")]
    pub gates: TemplateGates,
    #[serde(default, skip_serializing_if = "TemplateHandover::is_empty")]
    pub handover: TemplateHandover,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSkill {
    /// Lowercase letters and digits joined by hyphens.
    pub name: String,
    pub description: String,
    pub body: String,
}

/// What a bot asks before it does. Every field only holds it back: there is none that lets a step through unasked.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateGates {
    /// `ask`, `auto` or `plan`; none is how the server makes any new bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    /// `claude` for a second model's look at each step it asks about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    /// Steps always asked about.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ask: Vec<String>,
    /// Steps never taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub block: Vec<String>,
    /// Steps that need another manager's yes too. On a server with no other manager they are asked of the person.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub second_yes: Vec<String>,
}

impl TemplateGates {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Whom a bot gives work to, by the keys of the team's bots.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateHandover {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// Gives work only to those in `to`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limited: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<TemplateDelegate>,
    /// The bot that gets its work when it cannot go on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalate_to: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub escalate_on: Vec<EscalateOn>,
}

impl TemplateHandover {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateDelegate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ways: Vec<DelegateWay>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask_first: bool,
}

/// A task the board starts with. None is begun: the person moves the first one, and one that waits for others begins
/// once they are done, as any task does.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateTask {
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The bot it is given to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<TaskPriority>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// The task it is part of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The tasks it waits for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
}

/// A routine of one of its bots, made switched off.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRoutine {
    pub key: String,
    pub agent: String,
    pub name: String,
    pub prompt: String,
    pub schedule: Schedule,
    /// As a routine's steps, with a team bot's key in `bot`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<RoutineStep>,
    #[serde(default, skip_serializing_if = "TemplateRoutineSettings::is_empty")]
    pub settings: TemplateRoutineSettings,
}

/// Those of a routine's settings that name nothing of one server or person: no inbox, channel, table, calendar or
/// signing secret.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRoutineSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<RoutineInput>,
    #[serde(default)]
    pub missed: Missed,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub carry_report: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub report_only: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_at_limit: bool,
    /// The model its runs use; none is the bot's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_holds: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub otherwise: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gate: bool,
}

impl TemplateRoutineSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `GET /api/templates`: the ready-made teams and the person's own, theirs first.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Templates {
    pub templates: Vec<TemplateEntry>,
}

/// One of them. `POST /api/templates` with a [`TeamTemplate`] keeps one and answers with it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateEntry {
    pub id: String,
    /// The person's own, which `DELETE /api/templates/{id}` takes away.
    #[serde(default)]
    pub own: bool,
    pub template: TeamTemplate,
}

/// `POST /api/templates/{id}/instantiate`: makes the team.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UseTemplate {
    /// Made up by the app, once for each time the person asks. Sent again after a lost answer or a failure, it goes on
    /// with what was begun instead of making a second team.
    pub run: String,
    #[serde(default)]
    pub params: Vec<TemplateAnswer>,
    /// The IANA time zone its routines run in; `UTC` when none.
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateAnswer {
    pub key: String,
    pub value: String,
}

/// What was made. Each is an ordinary bot, task or routine from then on.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TemplateMade {
    pub bots: Vec<Bot>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub routines: Vec<Routine>,
    /// What could not be as the template says on this server, in the person's language.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// `POST /api/templates/export`: writes a template from some of the person's own bots. Nothing is kept by it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportTemplate {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub bots: Vec<String>,
    /// With their routines.
    #[serde(default)]
    pub routines: bool,
    /// With their tasks that are not closed.
    #[serde(default)]
    pub tasks: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportedTemplate {
    pub template: TeamTemplate,
    /// What was left out as it belongs to this server or person, in their language.
    #[serde(default)]
    pub left: Vec<String>,
}
