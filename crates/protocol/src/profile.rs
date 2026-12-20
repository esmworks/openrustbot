//! What a person tells their bots about themselves, and their own name and picture.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a person tells their bots about themselves. The bots read it in the person's own chats with them, never in a
/// group chat, where the others would read it through the bot.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// How the bots address the person, such as their first name.
    #[serde(default)]
    pub address_as: String,
    /// What the person does.
    #[serde(default)]
    pub occupation: String,
    /// Whether they use their bots mostly for work, for their own things, or both.
    #[serde(default)]
    pub focus: Option<ProfileFocus>,
    /// Kinds of work they want help with: `research`, `writing`, `documents`, `web`, `planning`, `code`, `learning`.
    #[serde(default)]
    pub help_with: Vec<String>,
    /// What they wrote about themselves for every bot to read.
    #[serde(default)]
    pub about: String,
}

/// What a person uses their bots for, mostly.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ProfileFocus {
    Work,
    Personal,
    Both,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `GET /api/profile` and `PUT /api/profile`: the person's own profile.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MyProfile {
    pub name: String,
    /// The address their account knows them by, when they came in through one.
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub profile: Profile,
    /// Whether they have a picture (`GET /api/profile/photo`).
    #[serde(default)]
    pub has_photo: bool,
}

/// `PUT /api/profile`: the person's name and profile, whole.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditProfile {
    pub name: String,
    #[serde(default)]
    pub profile: Profile,
}
