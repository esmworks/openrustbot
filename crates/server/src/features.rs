//! What a server can do beyond its usual work, each off until those who look after it turn it on. The list is closed:
//! a name that is not on it is refused, and one is added together with what it turns on. Turning one off stops it at
//! once and keeps what it made, so turning it on again goes on from there. The exception is what bots may do on the
//! server (`bot_admin.rs`): rights nobody remembers must not come back with a switch, so those go.
//!
//! A feature is read where it is used, each time ([`on`]), so nothing keeps running on an old answer.

use crate::App;
use protocol::{EditFeatures, Features};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// Bots look over the week's chats for repeated work and propose a skill for it (`skill_finder.rs`).
    ProactiveSkillProposals,
    /// Managers may give a bot of theirs rights over the server (`bot_admin.rs`).
    BotAdmin,
}

const ALL: [Feature; 2] = [Feature::ProactiveSkillProposals, Feature::BotAdmin];

impl Feature {
    fn key(self) -> &'static str {
        match self {
            Self::ProactiveSkillProposals => "feature.proactive_skill_proposals",
            Self::BotAdmin => "feature.bot_admin",
        }
    }

    /// Its name as the access log and the API write it.
    fn name(self) -> &'static str {
        match self {
            Self::ProactiveSkillProposals => "proactiveSkillProposals",
            Self::BotAdmin => "botAdmin",
        }
    }

    fn asked(self, edit: &EditFeatures) -> Option<bool> {
        match self {
            Self::ProactiveSkillProposals => edit.proactive_skill_proposals,
            Self::BotAdmin => edit.bot_admin,
        }
    }
}

/// Whether the feature is on now; one whose setting cannot be read is off.
pub async fn on(app: &App, feature: Feature) -> bool {
    match crate::usage::setting(app, feature.key()).await {
        Ok(v) => v.as_deref() == Some("1"),
        Err(e) => {
            tracing::warn!("cannot read whether {} is on: {e:#}", feature.name());
            false
        }
    }
}

pub async fn all(app: &App) -> Features {
    Features { proactive_skill_proposals: on(app, Feature::ProactiveSkillProposals).await, bot_admin: on(app, Feature::BotAdmin).await }
}

/// Turns on and off what `edit` names; the caller has seen that the person looks after the server.
pub async fn edit(app: &App, edit: &EditFeatures) -> anyhow::Result<()> {
    for feature in ALL {
        if let Some(on) = feature.asked(edit) {
            crate::usage::set_setting(app, feature.key(), on.then(|| "1".to_owned())).await?;
            if feature == Feature::BotAdmin && !on {
                crate::bot_admin::take_all_back(app).await?;
            }
        }
    }
    Ok(())
}

/// What `edit` turns on or off, for the access log: that a feature changed says little without which way.
pub fn fields_of(edit: &EditFeatures) -> Vec<String> {
    ALL.iter().filter_map(|f| f.asked(edit).map(|on| format!("{}:{}", f.name(), if on { "on" } else { "off" }))).collect()
}
