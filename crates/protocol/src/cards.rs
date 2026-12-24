//! Cards: what a bot shows in a chat during a turn, questions and forms it waits on or a status it keeps up to date,
//! and the person's answers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::{CardItem, ItemsLayout, ItemsTotal};
#[cfg(doc)]
use crate::{CatalogConnection, PageApp, items};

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
    /// The chat the card shows and waits in when not `chat`: a bot asked it while answering another bot, in a chat the
    /// person does not read, so it shows where the asking bot wrote from. Words written there answer it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_in: Option<String>,
    /// The server asked it itself, before it acts for the chat's owner (a change of a bot, a mail, a saved password):
    /// in a chat others read too, only the owner answers it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_server: bool,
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
    /// A service the bot needs and the person has not connected: the catalog entry's id ([`CatalogConnection::id`])
    /// and name, and what the bot needs it for in its words. Its button opens the service's page in the app. Nothing to
    /// answer; once the person connects it and the bot may use it, the bot is woken to go on and `connected` is set.
    #[serde(rename = "connect")]
    Connect {
        service: String,
        name: String,
        why: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        connected: bool,
    },
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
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
