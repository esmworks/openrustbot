//! How far a chat's agent reaches on the server's computer.
//!
//! **Its folders.** The default: the agent works in its working folder and the folders given beside it, and each
//! engine keeps it there in its own way (Claude's file tools and sandbox, Codex's sandbox, the permission check of the
//! agents that speak the Agent Client Protocol, the walls around codezal).
//!
//! **The whole computer** ([`crate::ChatSetup::whole_computer`]). A bot with full access in its owner's own chat is the
//! owner's own tool, as a coding agent the owner started on their own computer would be: it reads and changes files
//! anywhere the server's user may, so a request to work on a project in the owner's Documents is carried out rather
//! than refused halfway. The server decides when a chat gets it; a guest's, a group's or someone else's chat never
//! does. Three things stay closed even then: a command no access lets run ([`crate::safety`]), the folders the person
//! keeps as they are ([`crate::locked`]), and the server's own data folder, which holds its database, its keys and
//! every other person's chats. The chat's own folders inside the data folder stay open, as it works there.
//!
//! How surely the data stays closed depends on the engine. Claude's commands run in a sandbox that hides it and closes
//! what is in it to writes, though not a new file beside the folders that lead down to the chat's own. Codex, the
//! agents that speak the Agent Client Protocol and codezal's steps are refused when they name it ([`ServerData`]); a
//! command that builds the path as it runs is not seen there, and Codex runs the commands it knows only read unasked.

use crate::ChatSetup;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The server's data folder as a chat that reaches the whole computer is kept from it: closed but for the chat's
/// own folders.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerData {
    workdir: PathBuf,
    data: PathBuf,
    open: Vec<PathBuf>,
}

impl ServerData {
    /// What `setup` is kept from, or `None` when the chat stays in its folders (each engine keeps it there) or the
    /// server named no data folder.
    pub fn of(setup: &ChatSetup) -> Option<Self> {
        if !setup.whole_computer || setup.server_dir.as_os_str().is_empty() {
            return None;
        }
        let open = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
        Some(Self { workdir: setup.workdir.clone(), data: setup.server_dir.clone(), open })
    }

    /// With `dirs` in the data folder open too: what the engine itself keeps there for this chat's agent.
    pub fn with_own(mut self, dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        self.open.extend(dirs);
        self
    }

    /// Whether `path` (relative to the working folder when it is not absolute) is in the data folder and not in one
    /// of the chat's own folders there.
    pub fn closes(&self, path: &str) -> bool {
        let inside = |dir: &Path| crate::agents::inside(&self.workdir, dir, path);
        inside(&self.data) && !self.open.iter().any(|dir| inside(dir))
    }

    /// Whether an Agent Client Protocol permission request names a path the chat is kept from, in its fields or in
    /// the words of its command.
    pub fn closes_request(&self, params: &Value) -> bool {
        let command = params.pointer("/toolCall/rawInput/command").and_then(Value::as_str).unwrap_or_default();
        crate::agents::request_paths(params).iter().any(|p| self.closes(p)) || self.closes_command(command)
    }

    /// Whether a command names a path the chat is kept from: the data folder written out (quoted or with `\ ` where
    /// it has a space, from the root or the home), other than one of the chat's own folders in it, or any absolute,
    /// home or path word with a `..` in it (`../x`, `sub/../../x`) that leads into it. A path the command builds as
    /// it runs is not seen; where there is a sandbox, it keeps the data from the commands too.
    pub fn closes_command(&self, command: &str) -> bool {
        // As the shell reads it: the quotes and the escaped spaces gone.
        let text: String = command.replace("\\ ", " ").chars().filter(|c| !matches!(c, '"' | '\'')).collect();
        let open: Vec<String> = self.open.iter().filter_map(|o| o.strip_prefix(&self.data).ok()).map(|r| r.display().to_string()).collect();
        // Where the name goes on: the data folder itself, or a thing in it outside the chat's own folders.
        let past = |rest: &str| {
            let ends = |s: &str| s.chars().next().is_none_or(|c| c == '/' || c.is_whitespace() || ";|&<>()`,".contains(c));
            ends(rest) && !open.iter().any(|rel| rest.strip_prefix('/').and_then(|r| r.strip_prefix(rel.as_str())).is_some_and(ends))
        };
        // Where the name starts a path, not in the middle of a longer one (`./data/x` or `/srv/data/x` when the
        // folder is `/data`).
        let starts = |at: usize| text.get(..at).and_then(|before| before.chars().next_back()).is_none_or(|c| !(c.is_alphanumeric() || "._-".contains(c)));
        let named = data_forms(&self.data).iter().any(|form| text.match_indices(form.as_str()).any(|(at, _)| starts(at) && past(text.get(at + form.len()..).unwrap_or_default())));
        named
            || text
                .split(|c: char| c.is_whitespace() || "=;|&<>()`,".contains(c))
                .filter(|w| w.starts_with('/') || w.starts_with('~') || w.split('/').any(|part| part == ".."))
                .any(|w| self.closes(w))
    }

    /// Whether a tool's input (its path fields and any absolute or home path in it) names a path the chat is kept
    /// from.
    pub fn closes_input(&self, input: &Value) -> bool {
        self.closes_request(&serde_json::json!({ "toolCall": { "rawInput": input } }))
    }

    /// Why a step [`Self::closes_input`] refuses is refused, for the agent: what it named that is closed, as it wrote
    /// it, and the folders it may use. Told only that a folder is closed, an agent tried the same command in other
    /// words, as nothing said which of its paths was meant.
    pub fn refusal(&self, input: &Value) -> String {
        let open = self.open.iter().map(|o| format!("`{}`", o.display())).collect::<Vec<_>>().join(", ");
        let mut said = format!("The server's own data folder is closed to you, but for your own folders in it: {open}.");
        let Some(word) = self.closed_word(input) else { return said };
        let shown: String = word.chars().take(WORD_MOST).collect();
        said.push_str(&format!(" What is closed here is `{shown}`, so nothing of this step was done."));
        if word.split('/').any(|part| part == "..") {
            said.push_str(
                " A path with `..` is read from your working folder, not from where a `cd` led, and also in text a \
                 command only writes: write the path in full, or write the file with your file tool.",
            );
        }
        said
    }

    /// The first path or word of a step that leads into what is closed; none when only the whole text shows it, as
    /// where the folder's name has a space.
    fn closed_word(&self, input: &Value) -> Option<String> {
        let paths = crate::agents::request_paths(&serde_json::json!({ "toolCall": { "rawInput": input } }));
        if let Some(path) = paths.iter().find(|p| self.closes(p)) {
            return Some(path.to_string());
        }
        let command = input.get("command").and_then(Value::as_str)?;
        command
            .split(|c: char| c.is_whitespace() || "=;|&<>()`,\"'".contains(c))
            .filter(|w| w.starts_with('/') || w.starts_with('~') || w.split('/').any(|part| part == ".."))
            .find(|w| self.closes(w))
            .map(str::to_owned)
    }
}

/// The most of a refused path shown back.
const WORD_MOST: usize = 200;

/// The ways a command may write the data folder: as given, as the system sees it, and from the home.
fn data_forms(data: &Path) -> Vec<String> {
    let mut forms = vec![data.display().to_string()];
    if let Ok(real) = std::fs::canonicalize(data) {
        forms.push(real.display().to_string());
    }
    if let Some(home) = crate::platform::home() {
        for full in forms.clone() {
            if let Ok(rel) = Path::new(&full).strip_prefix(&home) {
                let rel = rel.display();
                forms.extend([format!("~/{rel}"), format!("$HOME/{rel}"), format!("${{HOME}}/{rel}")]);
            }
        }
    }
    forms.iter_mut().for_each(|f| *f = f.trim_end_matches('/').to_owned());
    forms.retain(|f| !f.is_empty());
    forms.sort();
    forms.dedup();
    forms
}

/// What in `dir` to close to keep everything in it closed but the `open` folders and what is inside them: `dir` itself
/// when none of them is in it, else each thing beside the way down to them, as it is now. A sandbox whose closing
/// rule outweighs its opening one cannot close `dir` and open a folder inside it again, so it closes these instead.
pub fn closed_around(dir: &Path, open: &[PathBuf]) -> Vec<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir_real = real(dir);
    let open: Vec<PathBuf> = open.iter().map(|o| real(o)).filter(|o| o.starts_with(&dir_real)).collect();
    if open.is_empty() {
        return vec![dir.to_path_buf()];
    }
    let mut out = vec![];
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for entry in entries.flatten() {
        let path = entry.path();
        let path_real = real(&path);
        if open.iter().any(|o| path_real.starts_with(o)) {
            continue;
        }
        let inner: Vec<PathBuf> = open.iter().filter(|o| o.starts_with(&path_real)).cloned().collect();
        if inner.is_empty() {
            out.push(path);
        } else {
            out.extend(closed_around(&path, &inner));
        }
    }
    out.sort();
    out
}

/// What the agent is told about its reach, after where it works.
pub const WHOLE_COMPUTER_NOTE: &str = "You may read and change files anywhere on this computer, not only in these folders: when the person asks you to work on a project elsewhere (their Documents, say), work on it where it is. The server's own data folder stays closed to you, but for your own folders in it.";

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(dir: &Path, whole: bool) -> ChatSetup {
        ChatSetup {
            workdir: dir.join("data/workspaces/b"),
            extra_dirs: vec![dir.join("data/shared/p")],
            server_dir: dir.join("data"),
            whole_computer: whole,
            ..Default::default()
        }
    }

    #[test]
    fn around_the_open_folders_everything_beside_the_way_down_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        for d in ["workspaces/b/inner", "workspaces/other", "shared/p", "shared/q", "private"] {
            std::fs::create_dir_all(data.join(d)).unwrap();
        }
        std::fs::write(data.join("openrustbot.sqlite"), "").unwrap();
        let open = [data.join("workspaces/b"), data.join("shared/p")];
        let closed = closed_around(&data, &open);
        let want: Vec<PathBuf> = ["openrustbot.sqlite", "private", "shared/q", "workspaces/other"].iter().map(|d| data.join(d)).collect();
        assert_eq!(closed, want);
        assert_eq!(closed_around(&data, &[dir.path().join("elsewhere")]), vec![data.clone()], "nothing open in it: all of it");
    }

    #[test]
    fn a_chat_in_its_folders_is_left_to_its_engine() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(ServerData::of(&setup(dir.path(), false)), None);
        assert_eq!(ServerData::of(&ChatSetup { server_dir: PathBuf::new(), ..setup(dir.path(), true) }), None);
    }

    #[test]
    fn the_whole_computer_is_open_but_the_server_s_data() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let closed = ServerData::of(&setup(d, true)).unwrap();
        let p = |rel: &str| d.join(rel).display().to_string();
        assert!(!closed.closes(&p("Documents/site/page.tsx")), "a project elsewhere is open");
        assert!(!closed.closes("notes.md"), "the working folder is open");
        assert!(!closed.closes(&p("data/shared/p/a.txt")), "the folder beside it is open");
        assert!(closed.closes(&p("data/openrustbot.sqlite")), "the database is closed");
        assert!(closed.closes(&p("data/workspaces/other/a.txt")), "another bot's folder is closed");
        assert!(closed.closes("../other/a.txt"), "a way out of the folder into the data is closed");
        let read = serde_json::json!({ "toolCall": { "rawInput": { "filePath": p("data/secret-key") } } });
        assert!(closed.closes_request(&read));
        assert!(closed.closes_input(&serde_json::json!({ "file_path": p("data/access-key") })));
        assert!(!closed.closes_input(&serde_json::json!({ "file_path": p("Documents/a.txt"), "pattern": "*.rs" })));
        let run = |command: String| serde_json::json!({ "toolCall": { "kind": "execute", "rawInput": { "command": command } } });
        assert!(closed.closes_request(&run(format!("cd /tmp && cat '{}'", p("data/access-key")))), "a command naming the data");
        assert!(!closed.closes_request(&run(format!("cd {} && git status", p("Documents/site")))), "a command elsewhere");
        assert!(!closed.closes_command(&format!("ls {}", p("data/workspaces/b"))), "its own folder named in a command");
        assert!(closed.closes_command(&format!("ls {}", p("data"))), "the data folder itself");
        assert!(!closed.closes_command(&format!("ls {}2/a", p("data"))), "a folder beside it whose name begins the same");
    }

    #[test]
    fn a_data_folder_is_named_only_where_a_path_starts_and_a_climb_through_dots_is_followed() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), server_dir: "/data".into(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        for open in ["python train.py --input ./data/train.csv", "ls /srv/project/data/x", "cat my-data/x", "ls sub/../notes"] {
            assert!(!closed.closes_command(open), "{open}");
        }
        for shut in ["cat sub/../../../openrustbot.sqlite", "ls --dir=/data/private", "cat //data/access-key", "cd /tmp; ls /data"] {
            assert!(closed.closes_command(shut), "{shut}");
        }
    }

    #[test]
    fn a_refusal_names_what_was_closed_and_the_folders_that_are_open() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), extra_dirs: vec!["/data/shared/p".into()], server_dir: "/data".into(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        let said = closed.refusal(&serde_json::json!({ "command": "cat notes.md && ls \"/data/private/x\"" }));
        assert!(said.contains("`/data/private/x`") && said.contains("`/data/workspaces/b`") && said.contains("`/data/shared/p`"), "{said}");
        assert!(!said.contains(".."), "nothing about dots where there are none: {said}");
        let said = closed.refusal(&serde_json::json!({ "command": "cd /data/workspaces/b/site/src && cat ../../a.txt" }));
        assert!(said.contains("`../../a.txt`") && said.contains("not from where a `cd` led"), "{said}");
        let said = closed.refusal(&serde_json::json!({ "file_path": "/data/access-key" }));
        assert!(said.contains("`/data/access-key`"), "{said}");
        // Named in a way no single word shows: still refused in words that help.
        let said = closed.refusal(&serde_json::json!({ "command": "x:/data/private" }));
        assert!(said.contains("`/data/workspaces/b`"), "{said}");
    }

    #[test]
    fn a_data_folder_with_a_space_is_seen_quoted_or_escaped() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Application Support/orb");
        let setup = ChatSetup { workdir: data.join("workspaces/b"), server_dir: data.clone(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        let (d, escaped) = (data.display().to_string(), data.display().to_string().replace(' ', "\\ "));
        assert!(closed.closes_command(&format!("cat \"{d}/secret-key\"")));
        assert!(closed.closes_command(&format!("cat '{d}'/access-key")));
        assert!(closed.closes_command(&format!("sqlite3 {escaped}/openrustbot.sqlite .tables")));
        assert!(!closed.closes_command(&format!("cat \"{d}/workspaces/b/notes.md\"")), "its own folder");
        assert!(!closed.closes_command("cd ~/Documents/site && git status"));
    }
}
