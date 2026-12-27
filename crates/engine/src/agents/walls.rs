//! The walls around an agent that speaks the Agent Client Protocol ([`crate::walls`]), where the server puts them up.
//!
//! These agents keep their sign-ins, settings and sessions in the server user's home, each in folders of its own naming,
//! and there is no way to hand them another place for all of it. In the Docker image that home is the server's data
//! folder itself. So the data is hidden, and of the home in it what is the user's own is opened again: its dot files and
//! folders, but for those of the engines that hold other chats' records. What an agent keeps there is shared by its
//! chats, as one sign-in is.

use super::AgentsConfig;
use crate::ChatSetup;
use crate::walls::Walls;
use std::path::{Path, PathBuf};

/// The engines' homes, which hold every chat's records and the logins the server renews.
const ENGINES: &[&str] = &[".claude", ".claude.json", ".codex", ".codezal"];

/// The folders an agent makes in a home, by the places programs commonly use and those the agents are documented with.
/// Made beforehand: the home itself is closed, so one could not be made there later.
const COMMON: &[&str] = &[".cache", ".config", ".local/bin", ".local/share", ".local/state", ".npm"];

fn of(agent: &str) -> &'static [&'static str] {
    match agent {
        "opencode" => &[".opencode"],
        "gemini" | "antigravity" => &[".gemini"],
        "kimi" => &[".kimi", ".kimi-code"],
        "cursor" => &[".cursor"],
        "copilot" => &[".copilot"],
        _ => &[],
    }
}

/// What a chat's agent `id`, started from `bin`, is kept from; `None` when the server hides nothing.
pub(super) fn walls(config: &AgentsConfig, id: &str, bin: &Path, setup: &ChatSetup) -> anyhow::Result<Option<Walls>> {
    if config.hidden.is_empty() {
        return Ok(None);
    }
    let mut open: Vec<PathBuf> = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
    for dir in &open {
        std::fs::create_dir_all(dir)?;
    }
    if let Some(home) = crate::platform::home().filter(|home| crate::walls::hides(&config.hidden, home)) {
        open.extend(own_of_home(&home, id)?);
    }
    let program = crate::walls::program(bin).ok_or_else(|| crate::cannot_start(bin, std::io::ErrorKind::NotFound.into()))?;
    let readable = program.parent().map(Path::to_path_buf).into_iter().collect();
    Ok(Some(Walls { hidden: config.hidden.clone(), open, readable }))
}

/// The dot files and folders of `home`, but for the engines' and links, which could lead anywhere in the data.
fn own_of_home(home: &Path, id: &str) -> std::io::Result<Vec<PathBuf>> {
    for dir in COMMON.iter().chain(of(id)) {
        std::fs::create_dir_all(home.join(dir))?;
    }
    let mut own = vec![];
    for entry in std::fs::read_dir(home)? {
        let entry = entry?;
        let name = entry.file_name();
        let dot = name.to_string_lossy().starts_with('.');
        if dot && !ENGINES.iter().any(|engine| name == *engine) && !entry.file_type()?.is_symlink() {
            own.push(entry.path());
        }
    }
    own.sort();
    Ok(own)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn of_a_home_in_the_data_only_what_is_the_user_s_own_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        for d in [".claude/projects", ".codex", ".codezal", ".gemini", ".ssh", "workspaces/other", "private"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        for f in ["access-key", "openrustbot.sqlite", ".claude.json", ".gitconfig"] {
            std::fs::write(home.join(f), "").unwrap();
        }
        crate::platform::symlink(&home.join("private"), &home.join(".link")).unwrap();
        let open = own_of_home(home, "cursor").unwrap();
        let names: Vec<String> = open.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, [".cache", ".config", ".cursor", ".gemini", ".gitconfig", ".local", ".npm", ".ssh"]);
    }

    #[test]
    fn a_server_that_hides_nothing_puts_up_no_walls() {
        assert_eq!(walls(&AgentsConfig::default(), "opencode", Path::new("/nonexistent"), &ChatSetup::default()).unwrap(), None);
    }
}
