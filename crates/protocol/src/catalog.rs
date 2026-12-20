//! The catalog of ready bots, routines and skills a person starts from.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use crate::Schedule;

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
