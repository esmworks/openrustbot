//! A new server set up by one of the person's bots. Under the add form, a press asks the account for a one-time
//! install code and opens a bot's chat with the task written in its text box: connect to the Linux machine over SSH
//! and run the install command with that code. Nothing goes until the person writes the machine's SSH address and
//! sends it, so they see what the bot is asked first.
//!
//! The code links the new server to the person's openrustbot.com account at the end of the install, so the server
//! comes to this app through the account's list and its access key never passes through the chat. The code works once
//! and for a short time; the bot is told not to keep it or write it back.

use crate::openrustbot::{self, Event};
use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, Incoming};

/// The address the install script is served at.
const INSTALL_SCRIPT: &str = "https://openrustbot.com/install.sh";

/// The bot that sets up a server for the person: one of their own, not archived or paused, that runs an agent able
/// to run commands rather than a script. The open chat's bot comes first, so the person gets the one they are with.
pub(crate) fn helper<'a>(bots: &'a [protocol::Bot], me: Option<&str>, open: Option<&str>) -> Option<&'a protocol::Bot> {
    let able = |b: &&protocol::Bot| {
        b.archived != Some(true)
            && b.paused != Some(true)
            && b.engine.as_deref() != Some("script")
            && b.owner.as_deref().is_none_or(|o| Some(o) == me)
    };
    bots.iter().filter(able).find(|b| open.is_some_and(|o| o == b.id)).or_else(|| bots.iter().find(able))
}

/// The command the bot runs on the new machine. The code comes in a line before the script, not as an argument, so
/// `ps` and sudo's log do not show it.
fn install_command(code: &str) -> String {
    format!("{{ echo OPENRUSTBOT_INSTALL_CODE={code}; curl -fsSL {INSTALL_SCRIPT}; }} | sudo bash -s -- --yes")
}

/// What the bot is asked; it ends where the person writes the machine's SSH address.
fn task(code: &str) -> String {
    t!("servers_bot_setup_task", command = install_command(code))
}

impl Host {
    /// The bot the add form offers to set up a new server with, while the app is signed in to the account that the
    /// install code comes from.
    pub(crate) fn server_helper(&self) -> Option<&protocol::Bot> {
        openrustbot::saved().signed_in()?;
        helper(self.store.bots(), self.me.as_ref().map(|m| m.id.as_str()), self.open_bot_id())
    }

    /// Asks the account for an install code, then opens `bot`'s chat with the task.
    pub(crate) fn set_up_server_with_bot(&mut self, bot: String) {
        if self.settings.server_busy {
            return;
        }
        let account = match openrustbot::saved().account() {
            Ok(account) => account,
            Err(e) => {
                self.said = Some(t!("servers_bot_setup_failed", why = format!("{e:#}")));
                return;
            }
        };
        self.settings.server_busy = true;
        self.said = None;
        let name = t!("servers_bot_setup_name").to_owned();
        self.spawn(async move {
            let code = account.install_code(&name).await.map_err(|e| openrustbot::failed_text(&e));
            Some(Incoming::Panel(Loaded::Openrustbot(Event::BotSetup(bot, code))))
        });
    }

    pub(crate) fn server_bot_setup_event(&mut self, bot: String, code: Result<String, String>) {
        self.settings.server_busy = false;
        match code {
            Ok(code) => {
                self.settings.server_form = false;
                self.ask_bot(&bot, &task(&code));
            }
            Err(why) => self.said = Some(t!("servers_bot_setup_failed", why = why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str, owner: Option<&str>) -> protocol::Bot {
        protocol::Bot { id: id.into(), name: id.into(), owner: owner.map(Into::into), ..Default::default() }
    }

    #[test]
    fn the_open_bot_helps_when_it_can_else_the_first_that_can() {
        let mut bots = vec![bot("a", Some("me")), bot("b", None), bot("c", Some("me"))];
        assert_eq!(helper(&bots, Some("me"), Some("c")).map(|b| b.id.as_str()), Some("c"));
        assert_eq!(helper(&bots, Some("me"), None).map(|b| b.id.as_str()), Some("a"));
        bots[2].paused = Some(true);
        assert_eq!(helper(&bots, Some("me"), Some("c")).map(|b| b.id.as_str()), Some("a"), "a paused bot runs no turn");
    }

    #[test]
    fn only_the_persons_own_agents_help() {
        let mut script = bot("script", Some("me"));
        script.engine = Some("script".into());
        let mut archived = bot("archived", Some("me"));
        archived.archived = Some(true);
        let bots = vec![bot("shared", Some("someone")), script, archived];
        assert!(helper(&bots, Some("me"), Some("shared")).is_none());
    }

    #[test]
    fn the_code_rides_in_a_line_before_the_script_not_on_the_command_line() {
        let command = install_command("ABCDE-FGHJK-MNPQR-STUVW");
        assert_eq!(command, "{ echo OPENRUSTBOT_INSTALL_CODE=ABCDE-FGHJK-MNPQR-STUVW; curl -fsSL https://openrustbot.com/install.sh; } | sudo bash -s -- --yes");
    }
}
