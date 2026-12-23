//! Routines: work a bot does by itself on a schedule or a trigger, its steps, settings and versions.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::{CalendarTrigger, EmailTrigger, ResultPlace, RoutineCheck, SlackTrigger, TableTrigger, TeamsTrigger, TelegramTrigger, VersionStats, WaitOn, WhatsAppTrigger};
#[cfg(doc)]
use crate::routine_parts;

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
    /// Whether this is what follows the person's work, which one switch turns on (`EditMemorySettings::work_finder`).
    /// The person never made a routine, so apps show it as their assistant's doing and leave it out of the routines.
    #[serde(default)]
    pub follows_work: bool,
    /// When it last looked over the person's work and finished, at its time or when asked, Unix milliseconds; only for
    /// the one that follows it. `last_run_at` holds its times alone.
    #[serde(default)]
    pub looked_at: Option<i64>,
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
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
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
    /// It also runs for each new mail that passes the filter: in its owner's connected Gmail or Outlook inbox, or to
    /// the bot's own address.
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
    /// It also runs for each new message in a Telegram group its bot's Telegram bot is in.
    #[serde(default)]
    pub telegram: Option<TelegramTrigger>,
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
    /// A call to its web address that repeats an alert is held back rather than run: one whose alert a run still goes
    /// on or a call waits in line with, and one whose alert woke the routine three times in a day.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold_repeats: bool,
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

debug_without_secrets!(RoutineSettings {
    ends_on, inputs, missed, carry_report, on_startup, model, watch_url, watch_tool, check_url, check_holds, check_table, check_file, check_arrived, check_again_minutes, report_only, skip_at_limit, hook_filter, send_to, run_in, email, table, slack, teams, telegram, calendar, whatsapp, hook_post, hold_repeats, checks, otherwise, gate;
    hook_secret
});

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
