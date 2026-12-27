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
//! What keeps the data closed is the system around the process, where there is one: Claude's sandbox, which hides it and
//! closes what is in it to writes, though not a new file beside the folders that lead down to the chat's own, and the
//! walls around codezal and around Codex in the Docker image. Beside that, the file tools of every engine are refused a
//! path in it ([`ServerData`]).
//!
//! **A command's words are not judged.** What a command reaches cannot be told from its text: a script or a path built
//! as it runs was never seen, while the bot's own files (`cd site; cat ../notes`), a pattern or a text it wrote were
//! taken for a way into the data, and long work stopped halfway. A chat gets this reach only from who runs or
//! administers the server, so what holds its commands is the system, or, where there is no wall, the container.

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

    /// Whether an Agent Client Protocol permission request is for a file tool's step on a path the chat is kept from.
    /// One that runs a command never is, whatever it names (see the module).
    pub fn closes_request(&self, params: &Value) -> bool {
        file_paths(params).iter().any(|p| self.closes(p))
    }

    /// Whether a file tool's input names a path the chat is kept from, as [`Self::closes_request`] tells.
    pub fn closes_input(&self, input: &Value) -> bool {
        self.closes_request(&serde_json::json!({ "toolCall": { "rawInput": input } }))
    }

    /// Why a step [`Self::closes_input`] refuses is refused, for the agent: the path it named that is closed, and the
    /// folders it may use. Told only that a folder is closed, an agent tried the same step again in other words.
    pub fn refusal(&self, input: &Value) -> String {
        let open = self.open.iter().map(|o| format!("`{}`", o.display())).collect::<Vec<_>>().join(", ");
        let mut said = format!("The server's own data folder is closed to you, but for your own folders in it: {open}.");
        let paths = file_paths(&serde_json::json!({ "toolCall": { "rawInput": input } }));
        if let Some(path) = paths.iter().find(|p| self.closes(p)) {
            let shown: String = path.chars().take(PATH_MOST).collect();
            said.push_str(&format!(" What is closed here is `{shown}`, so nothing of this step was done."));
        }
        said
    }
}

/// The paths a request works on as a file tool's; none for one that runs a command. An agent tells the two apart by the
/// step's kind. Some file tools call what they do `command` too (`view`, `create`), so without a kind only a step with a
/// command and no place beside it is taken for one to run.
fn file_paths(params: &Value) -> Vec<String> {
    let call = &params["toolCall"];
    let input = &call["rawInput"];
    let named: Vec<String> = ["path", "filePath", "file_path", "filepath"].iter().filter_map(|key| input[key].as_str()).map(str::to_owned).collect();
    let located = call["locations"].as_array().is_some_and(|l| !l.is_empty());
    match call["kind"].as_str() {
        // The places beside a command to run are read out of its words; a file field is the step's own.
        Some("execute") => named,
        Some("read" | "edit" | "delete" | "move") => crate::agents::request_paths(params),
        _ if input["command"].is_null() || located || !named.is_empty() => crate::agents::request_paths(params),
        _ => vec![],
    }
}

/// The most of a refused path shown back.
const PATH_MOST: usize = 200;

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
    }

    #[test]
    fn a_command_is_not_judged_by_the_paths_in_its_words() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), server_dir: "/data".into(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        for command in ["cd site; cat ../notes.md", "grep -rn '/data' src", "ls /data/shared/*/", "cat > a.js <<'E'\nimport '../../x'\nE"] {
            assert!(!closed.closes_input(&serde_json::json!({ "command": command })), "{command}");
            // Agents tell the places they read out of a command beside it.
            let asked = serde_json::json!({ "toolCall": { "kind": "execute", "rawInput": { "command": command }, "locations": [{ "path": "/data/x" }] } });
            assert!(!closed.closes_request(&asked), "{command}");
        }
        // A file tool whose field for what it does is called `command` still names a file.
        assert!(closed.closes_input(&serde_json::json!({ "command": "view", "path": "/data/access-key" })));
        let place = serde_json::json!([{ "path": "/data/access-key" }]);
        for call in [
            serde_json::json!({ "kind": "edit", "rawInput": { "command": "create", "target": "x" }, "locations": place }),
            serde_json::json!({ "rawInput": { "command": "create" }, "locations": place }),
            serde_json::json!({ "kind": "execute", "rawInput": { "command": "view", "path": "/data/access-key" } }),
        ] {
            assert!(closed.closes_request(&serde_json::json!({ "toolCall": call })), "{call}");
        }
    }

    #[test]
    fn a_refusal_names_what_was_closed_and_the_folders_that_are_open() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), extra_dirs: vec!["/data/shared/p".into()], server_dir: "/data".into(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        let said = closed.refusal(&serde_json::json!({ "file_path": "/data/private/x" }));
        assert!(said.contains("`/data/private/x`") && said.contains("`/data/workspaces/b`") && said.contains("`/data/shared/p`"), "{said}");
    }
}
