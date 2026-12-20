//! A bot's own browser and computer: the browser profiles that keep its sign-ins, and whether the server can give it
//! either.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
#[cfg(doc)]
use crate::UpdateBot;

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
