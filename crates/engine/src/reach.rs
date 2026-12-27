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
//! A Codex behind the system's walls ([`crate::codex_home`]) is held by those alone.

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
    /// home or path word with a `..` in it (`../x`, `sub/../../x`) that leads into it, read from where the `cd` the
    /// command begins with leads ([`Led`]). A path the command builds as it runs is not seen; where there is a sandbox,
    /// it keeps the data from the commands too.
    pub fn closes_command(&self, command: &str) -> bool {
        let text = unquoted(command);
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
        named || self.closed_in(&text).is_some()
    }

    /// The first word of a command's text that leads into what is closed.
    fn closed_in<'a>(&self, text: &'a str) -> Option<&'a str> {
        let led = Led::of(text);
        let places = |part: &'a str| {
            part.split(|c: char| c.is_whitespace() || "=;|&<>()`,".contains(c))
                .filter(|w| w.starts_with('/') || w.starts_with('~') || w.split('/').any(|part| part == ".."))
        };
        let from_there = |w: &str| if w.starts_with(['/', '~']) { self.closes(w) } else { self.closes(&format!("{}/{w}", led.to)) };
        places(led.before).find(|w| self.closes(w)).or_else(|| places(led.there).find(|w| from_there(w))).or_else(|| places(led.after).find(|w| self.closes(w)))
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
                " A path with `..` is read from your working folder, also in text a command only writes, unless the \
                 command begins with `cd <folder> &&`: begin it so, write the path in full, or write the file with your \
                 file tool.",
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
        self.closed_in(&unquoted(command)).map(str::to_owned)
    }
}

/// A command as the shell reads it: the quotes and the escaped spaces gone.
fn unquoted(command: &str) -> String {
    command.replace("\\ ", " ").chars().filter(|c| !matches!(c, '"' | '\'')).collect()
}

/// Words after which a later part of a command may run somewhere else than its first `cd` led.
const MOVES: &[&str] = &["cd", "pushd", "popd", "-C", "--directory", "-execdir", "cwd", "--cwd"];

/// The part of a command that is sure to run where the `cd` it begins with led, so a `..` in it is read from there: a
/// bot that works in a folder of its own names the files beside that folder so. Only what is certain counts, and the
/// rest is read from the working folder as before:
/// - the folder is written out plainly, with nothing the shell would fill in;
/// - what follows runs only if the `cd` went through (`cd sub && …`, up to where that chain ends), or the folder is
///   given in full and is there, so the `cd` cannot fail. A shell may still stand where an earlier command left it,
///   and a `cd sub;` that fails there leaves the rest a level higher than it looks;
/// - nothing after it moves again.
struct Led<'a> {
    /// The `cd` itself, or nothing.
    before: &'a str,
    /// The folder it leads to, as written.
    to: &'a str,
    /// What runs there.
    there: &'a str,
    /// What may run elsewhere: all of it when nothing is certain.
    after: &'a str,
}

impl<'a> Led<'a> {
    fn of(text: &'a str) -> Self {
        Self::found(text).unwrap_or(Led { before: "", to: "", there: "", after: text })
    }

    fn found(text: &'a str) -> Option<Self> {
        let rest = text.trim_start().strip_prefix("cd")?;
        let folder = rest.trim_start_matches([' ', '\t']);
        if folder.len() == rest.len() || folder.starts_with('-') {
            return None;
        }
        let end = folder.find(|c: char| !(c.is_alphanumeric() || "._-/+@".contains(c))).filter(|end| *end > 0)?;
        let (to, rest) = folder.split_at_checked(end)?;
        let rest = rest.trim_start_matches([' ', '\t']);
        let sure = to.starts_with('/') && Path::new(to).is_dir();
        let chained = rest.strip_prefix("&&");
        let tail = match chained {
            Some(tail) => tail,
            None if sure => rest.strip_prefix([';', '\n'])?,
            None => return None,
        };
        let moves = |w: &str| MOVES.contains(&w) || w.contains("chdir");
        if tail.split(|c: char| c.is_whitespace() || "=;|&<>()`,{}".contains(c)).any(moves) {
            return None;
        }
        let (there, after) = tail.split_at_checked(if sure { tail.len() } else { chain_end(tail) })?;
        Some(Led { before: text.get(..text.len() - tail.len())?, to, there, after })
    }
}

/// Where a chain of `&&` ends: at the first `;`, line, `||` or `&` alone. A pipe is a part of the chain.
fn chain_end(text: &str) -> usize {
    let mut before = ' ';
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let twice = chars.peek().is_some_and(|(_, next)| *next == c);
        match c {
            ';' | '\n' => return at,
            '|' if twice => return at,
            '&' if twice => {
                chars.next();
            }
            // `2>&1` sends one output where the other goes, and ends nothing.
            '&' if before != '>' => return at,
            _ => {}
        }
        before = c;
    }
    text.len()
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
    fn a_climb_through_dots_is_read_from_where_the_command_s_first_cd_led() {
        let dir = tempfile::tempdir().unwrap();
        let data = std::fs::canonicalize(dir.path()).unwrap().join("data");
        let work = data.join("workspaces/b");
        std::fs::create_dir_all(work.join("site/src")).unwrap();
        std::fs::create_dir_all(data.join("private")).unwrap();
        let setup = ChatSetup { workdir: work.clone(), extra_dirs: vec![data.join("shared/p")], server_dir: data.clone(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        let w = work.display();
        for open in [
            "cd site && cat ../notes.md".to_owned(),
            "cd site/src && cat ../../a.txt | head -3 && ls ../ 2>&1 | tail ../b.txt".into(),
            "cd 'site' && python3 ../run.py --out=../out".into(),
            "cd new && cat ../notes.md".into(),
            format!("cd {w}/site; cat ../a.txt; ls ..\ncat ../b.txt"),
            format!("cd {w}/site/src\nsed -n 1,5p ../../a.txt"),
        ] {
            assert!(!closed.closes_command(&open), "{open}");
        }
        for shut in [
            // Past its own folder from there too.
            "cd site && cat ../../other/a.txt".to_owned(),
            "cd site/src && cat ../../../../secret-key".into(),
            format!("cd {w}/site; cat ../../other/a.txt"),
            // The folder it leads to is closed itself.
            "cd ../other && ls".into(),
            format!("cd {}/private && cat ../secret-key", data.display()),
            // Not sure to run there: the cd may have failed, or something moves again.
            "cd site; cat ../a.txt".into(),
            "cd site && ls; cat ../a.txt".into(),
            "cd site && ls || cat ../a.txt".into(),
            "cd site & cat ../a.txt".into(),
            "cd site | cat ../a.txt".into(),
            "cd site || cat ../a.txt".into(),
            format!("cd {w}/gone; cat ../a.txt"),
            format!("cd {w}/site; cd /tmp; cat ../a.txt"),
            "cd site && python3 -c 'import os; os.chdir(1); open(../a.txt)'".into(),
            "cd site && git -C /srv log ../a.txt".into(),
            // Where it leads is not written out.
            "cd $D && cat ../a.txt".into(),
            "cd - && cat ../a.txt".into(),
            "cd && cat ../a.txt".into(),
            "cd s* && cat ../a.txt".into(),
            "cdx site && cat ../a.txt".into(),
            "echo a; cd site && cat ../a.txt".into(),
        ] {
            assert!(closed.closes_command(&shut), "{shut}");
        }
        // A link in its folder that leads elsewhere is followed before the `..`.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(data.join("private"), work.join("link")).unwrap();
            assert!(closed.closes_command("cd link && cat ../secret-key"));
        }
    }

    #[test]
    fn a_refusal_names_what_was_closed_and_the_folders_that_are_open() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), extra_dirs: vec!["/data/shared/p".into()], server_dir: "/data".into(), whole_computer: true, ..Default::default() };
        let closed = ServerData::of(&setup).unwrap();
        let said = closed.refusal(&serde_json::json!({ "command": "cat notes.md && ls \"/data/private/x\"" }));
        assert!(said.contains("`/data/private/x`") && said.contains("`/data/workspaces/b`") && said.contains("`/data/shared/p`"), "{said}");
        assert!(!said.contains(".."), "nothing about dots where there are none: {said}");
        let said = closed.refusal(&serde_json::json!({ "command": "ls; cd site/src; cat ../../a.txt" }));
        assert!(said.contains("`../../a.txt`") && said.contains("begins with `cd <folder> &&`"), "{said}");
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
