//! Where a chat keeps the agent's id of its session, next to the server's id of the session it stands for: a chat started
//! over gets a new server id, and so a new agent session. The account it was opened on is noted too.

use super::{Agent, AgentsConfig};
use crate::{ChatSetup, write_private};
use std::path::PathBuf;

/// What is noted of the session a chat goes on with.
pub(super) enum Noted {
    Nothing,
    /// It was opened on another account than the agent runs on, which cannot open it.
    OnAnotherAccount,
    Session(String),
}

fn file(setup: &ChatSetup, agent: &str) -> PathBuf {
    setup.private_dir.join(format!("acp-{agent}-session"))
}

pub(super) fn read(config: &AgentsConfig, setup: &ChatSetup, agent: &str) -> Noted {
    let text = std::fs::read_to_string(file(setup, agent)).unwrap_or_default();
    let mut fields = text.split_whitespace();
    let (Some(ours), Some(theirs), account) = (fields.next(), fields.next(), fields.next()) else { return Noted::Nothing };
    if ours != setup.session_id {
        return Noted::Nothing;
    }
    if account != config.account_name().as_deref() {
        return Noted::OnAnotherAccount;
    }
    Noted::Session(theirs.to_owned())
}

impl Agent {
    /// The chat's session, when the account the agent runs on has it. One opened on another account is not asked for:
    /// it counts as lost, so the new one is told the exchange so far.
    pub(super) fn kept_session(&mut self) -> Option<String> {
        match read(&self.config, &self.setup, self.spec.id) {
            Noted::Nothing => None,
            Noted::OnAnotherAccount => {
                self.lost = true;
                None
            }
            Noted::Session(session) => Some(session),
        }
    }

    pub(super) fn keep_session(&self, session: &str) -> std::io::Result<()> {
        write_private(&file(&self.setup, self.spec.id), &format!("{} {session} {}\n", self.setup.session_id, self.config.account_name().unwrap_or_default()))
    }

    pub(super) fn forget_session(&mut self) {
        self.session = None;
        self.spend.forget();
        let _ = std::fs::remove_file(file(&self.setup, self.spec.id));
    }
}
