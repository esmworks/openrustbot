//! The walls around an agent that speaks the Agent Client Protocol ([`crate::walls`]), where the server puts them up.
//!
//! These agents keep their sign-ins, settings and sessions in the server user's home, each in folders of its own naming.
//! In the Docker image that home is the server's data folder itself. So a chat's agent gets a home of its own
//! ([`crate::user_home`]) with the agent's folders in it. What an agent keeps there is shared by its chats, as one sign-in
//! is; and as a chat's commands can change it, the agent is never run without walls, not even to list its models.

use super::AgentsConfig;
use crate::ChatSetup;
use crate::user_home::{Env, Kept, UserHome};
use crate::walls::Walls;
use std::path::{Path, PathBuf};

/// The folders an agent keeps in a home, as it documents them: those it writes, and those it only reads, where its
/// program or another program's sign-in lies.
fn folders(agent: &str) -> Kept<'static> {
    let (own, read): (&[&str], &[&str]) = match agent {
        "opencode" => (&[".config/opencode", ".local/share/opencode", ".local/state/opencode", ".cache/opencode"], &[".opencode"]),
        "gemini" | "antigravity" => (&[".gemini"], &[]),
        "kimi" => (&[".kimi", ".kimi-code"], &[]),
        "cursor" => (&[".cursor", ".config/cursor"], &[".local/share/cursor-agent"]),
        "copilot" => (&[".copilot"], &[".config/gh", ".config/github-copilot"]),
        _ => (&[], &[]),
    };
    Kept { own, read, persons: false }
}

/// Makes the folders the agent `id` keeps in `home`. Inside the macOS profile ([`crate::seatbelt`]) it cannot make the
/// ones above them itself, as programs lie in those too, and it does not start without its own.
pub(super) fn make_folders(id: &str, home: &Path) -> std::io::Result<()> {
    folders(id).own.iter().try_for_each(|rel| std::fs::create_dir_all(home.join(rel)))
}

/// What a chat's agent `id`, started from `bin`, is kept from, with what its environment tells of its home; `None` when
/// the server hides nothing.
pub(super) fn walls(config: &AgentsConfig, id: &str, bin: &Path, setup: &ChatSetup) -> anyhow::Result<Option<(Walls, Env)>> {
    if config.hidden.is_empty() {
        return Ok(None);
    }
    let mut open: Vec<PathBuf> = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
    for dir in &open {
        std::fs::create_dir_all(dir)?;
    }
    // The chat's own OpenCode database lies in the data folder hidden from its agent; open only its folder.
    if id == "opencode" && let Some(db) = &setup.opencode_db {
        if let Some(parent) = db.parent() {
            std::fs::create_dir_all(parent)?;
            let _ = crate::platform::set_mode(parent, 0o700);
            open.push(parent.to_path_buf());
        }
    }
    let private = std::path::absolute(&setup.private_dir)?;
    let kept = Kept { persons: setup.whole_computer, ..folders(id) };
    let home = crate::user_home::prepare(&config.hidden, crate::platform::home().as_deref(), &private, kept)?.unwrap_or_default();
    let UserHome { open: home_open, mut readable, env } = home;
    open.extend(home_open);
    if let Some(account) = &config.account {
        std::fs::create_dir_all(account)?;
        open.push(account.clone());
    }
    let program = crate::walls::program(bin).ok_or_else(|| crate::cannot_start(bin, std::io::ErrorKind::NotFound.into()))?;
    readable.extend(program.parent().map(Path::to_path_buf));
    Ok(Some((Walls { hidden: config.hidden.clone(), open, readable }, env)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_hides_nothing_puts_up_no_walls() {
        assert_eq!(walls(&AgentsConfig::default(), "opencode", Path::new("/nonexistent"), &ChatSetup::default()).unwrap(), None);
    }

    #[test]
    fn no_agent_may_write_where_programs_or_the_shell_s_and_git_s_settings_lie() {
        for agent in crate::agents::AGENTS {
            for own in folders(agent.id).own {
                assert!(![".local", ".local/bin", ".local/lib", ".local/share", ".config", ".config/git", ".ssh"].contains(own), "{}: {own}", agent.id);
            }
        }
    }
}
