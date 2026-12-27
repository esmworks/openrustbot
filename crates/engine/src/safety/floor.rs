//! The commands never run in one chat: those no chat runs ([`super::catastrophic`]), and those that remove the folders
//! every bot works in.
//!
//! In a container the data folder holds every bot's files and the server's database, and an agent without walls of its
//! own writes in all of it. One `rm -rf ../*` from its working folder, a slip while tidying up, would take them all. So
//! removing the data folder, or a folder on the way from it down to the chat's own, is refused like removing a home.
//! Nothing else is read out of a command here: what it reads, writes or removes further down is not judged by its words
//! ([`crate::reach`]).

use super::{REFUSED, catastrophic, home_written_out, removes};
use crate::ChatSetup;
use std::path::{Component, Path, PathBuf};

/// What the agent is told when a command would remove the folders every bot works in.
pub const REFUSED_DATA: &str = "This command would remove the server's data folder, or a folder in it that holds other bots' work beside yours; it is never run, whatever is allowed. To remove something of your own, name it in full.";

/// What a chat's commands may never do.
#[derive(Debug, Clone, Default)]
pub struct Floor {
    workdir: PathBuf,
    /// The server's data folder, by each path it goes by; empty when the server named none.
    data: Vec<PathBuf>,
    /// The chat's own folders, by each path they go by.
    own: Vec<PathBuf>,
}

impl Floor {
    pub fn of(setup: &ChatSetup) -> Self {
        let own = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).chain(std::iter::once(&setup.private_dir));
        Self { workdir: setup.workdir.clone(), data: forms(&setup.server_dir), own: own.flat_map(|dir| forms(dir)).collect() }
    }

    /// Why `command` is never run in this chat, for the agent; `None` when it may be.
    pub fn refuses(&self, command: &str) -> Option<&'static str> {
        if catastrophic(command) {
            return Some(REFUSED);
        }
        let flat = command.replace("\\\n", " ");
        removes(&flat, &|path, moved| self.holds_others(path, moved)).then_some(REFUSED_DATA)
    }

    /// Whether `path` is the data folder, a folder above it, or one between it and a folder of the chat's own. A
    /// relative path after a `cd` is not known, so it is not taken for one.
    fn holds_others(&self, path: &str, moved: bool) -> bool {
        let Some(at) = self.place(path, moved) else { return false };
        if self.data.iter().any(|data| data.starts_with(&at)) {
            return true;
        }
        let in_data = |dir: &Path| self.data.iter().any(|data| dir.starts_with(data));
        in_data(&at) && !self.own.iter().any(|own| at.starts_with(own)) && self.own.iter().any(|own| own.starts_with(&at))
    }

    /// The folder a removal of `path` empties, in full: everything in a folder (`x/*`) is that folder.
    fn place(&self, path: &str, moved: bool) -> Option<PathBuf> {
        let written = home_written_out(path);
        let folder = match written.trim_end_matches('/') {
            "*" => ".",
            "" => "/",
            inner => inner.strip_suffix("/*").unwrap_or(inner),
        };
        let full = match folder.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => crate::platform::home()?.join(rest.trim_start_matches('/')),
            Some(_) => return None,
            None if folder.starts_with('/') || folder.is_empty() => Path::new("/").join(folder),
            None if moved => return None,
            None => self.workdir.join(folder),
        };
        Some(without_dots(&full))
    }
}

/// A folder as given and as the system sees it, links followed; none for one that was not given.
fn forms(dir: &Path) -> Vec<PathBuf> {
    if dir.as_os_str().is_empty() {
        return vec![];
    }
    let mut forms = vec![without_dots(dir)];
    forms.extend(std::fs::canonicalize(dir).ok().filter(|real| real != dir));
    forms
}

/// The path with its `.` and `..` taken out, as a shell reads them.
fn without_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor() -> Floor {
        Floor::of(&ChatSetup {
            workdir: "/srv/orb/workspaces/b".into(),
            extra_dirs: vec!["/srv/orb/shared/p".into(), "/srv/orb/workspaces/b/site".into()],
            private_dir: "/srv/orb/private/c".into(),
            server_dir: "/srv/orb".into(),
            ..Default::default()
        })
    }

    #[test]
    fn a_slip_that_would_remove_every_bot_s_folders_is_never_run() {
        for command in [
            "rm -rf ../*",
            "rm -rf ..",
            "rm -rf ../../",
            "rm -rf /srv/orb",
            "rm -rf /srv/orb/*",
            "rm -rf \"/srv/orb/workspaces\"",
            "rm -rf /srv/orb/workspaces/b/../*",
            "rm -rf /srv/orb/private /tmp/x",
            "cd site && rm -rf /srv/orb/workspaces/*",
            "sudo rm -r /srv/orb/shared",
            "bash -c 'rm -rf ../*'",
            "find /srv/orb/workspaces -name '*.log' -delete",
            "chmod -R 700 /srv/orb",
        ] {
            assert_eq!(floor().refuses(command), Some(REFUSED_DATA), "{command}");
        }
        assert_eq!(floor().refuses("rm -rf ~"), Some(REFUSED), "what no chat runs keeps its own reason");
    }

    #[test]
    fn work_in_the_chat_s_own_folders_and_what_a_command_only_names_goes_on() {
        for command in [
            "rm -rf *",
            "rm -rf ./build ../b/dist",
            "rm -rf /srv/orb/workspaces/b/build",
            "rm -rf /srv/orb/workspaces/b/*",
            "rm -rf /srv/orb/workspaces/b/site",
            "rm -rf /srv/orb/shared/p/old",
            // From a folder inside its own, which only the shell knows.
            "cd site; rm -rf ../dist",
            "cd site && rm -rf ../*",
            "rm -rf /srv/orbit/x /srv/project/orb",
            "cat /srv/orb/access-key",
            "grep -rn /srv/orb src",
            "ls ..",
            "find .. -name notes.md",
            "echo rm -rf ../*",
            "rm ../note.md",
        ] {
            assert_eq!(floor().refuses(command), None, "{command}");
        }
        // A server that named no data folder adds nothing.
        assert_eq!(Floor::default().refuses("rm -rf ../*"), None);
    }
}
