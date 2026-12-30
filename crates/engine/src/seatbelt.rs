//! On macOS, an agent that runs through the Agent Client Protocol is started inside a Seatbelt profile that lets it
//! write only where its work is: its working folder and the folders given beside it, the system's temporary folders,
//! and its own settings and caches (the dot folders of the home folder and `~/Library`). The permission gate already
//! refuses steps that name a path outside them, but a command can write anywhere without naming it; the profile
//! stops that at the system. The person's own folders (Documents, Desktop…), the shell's start files, `~/.ssh`,
//! launch agents, the folders the person keeps as they are and the server's private folder stay closed to writes.
//! An agent with full access runs as it is, and so does one whose chat reaches the whole computer (`crate::reach`), whose
//! steps a person lets through wherever they go, and one that puts its own commands in a Seatbelt profile
//! (macOS does not let a sandboxed program apply another, so it would fail to run any command).

use crate::ChatSetup;
use std::path::{Path, PathBuf};

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Agents that run their commands in a Seatbelt profile of their own.
const SANDBOXES_ITSELF: [&str; 1] = ["gemini"];

/// Files and folders of the home folder a program changes to run something later, or to log in elsewhere: closed
/// even though the dot folders are open.
const HOME_CLOSED: [&str; 18] = [
    ".ssh",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".profile",
    ".cshrc",
    ".tcshrc",
    ".config/fish",
    ".local/bin",
    ".gitconfig",
    ".config/git",
    "Library/LaunchAgents",
];

/// A path as the kernel sees it (`/tmp` is `/private/tmp`), so the profile matches; as it is when it does not exist.
fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned())
}

fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""))
}

fn regex_escaped(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "\\.^$|?*+()[]{}\"".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The folders above `paths`, up to but not counting the root. The sandbox matches a rule by the path a thing has
/// when it is used, so renaming one of these would carry a folder closed by its path out from under its rule; a rule
/// on each of them (`literal`, which leaves what is inside them as it is) keeps them where they are.
pub(crate) fn above(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = paths.iter().flat_map(|p| p.ancestors().skip(1)).filter(|a| a.parent().is_some()).map(Path::to_path_buf).collect();
    out.sort();
    out.dedup();
    out
}

/// The profile: writes only under `open`, `work` and, with `home`, its dot folders and `Library`; never under
/// `closed`, except in `work`; never under `locked` or the home's files that run something later, even in `work`;
/// and the folders above the closed and locked ones are not moved or removed.
pub fn profile(open: &[PathBuf], work: &[PathBuf], closed: &[PathBuf], locked: &[PathBuf], home: Option<&Path>) -> String {
    let subpaths = |ps: &[PathBuf]| ps.iter().map(|p| format!("(subpath {})", quoted(&real(p)))).collect::<Vec<_>>().join("\n  ");
    let mut allow: Vec<String> = open.iter().chain(work).map(|p| format!("(subpath {})", quoted(&real(p)))).collect();
    allow.extend(["(literal \"/dev/null\")", "(literal \"/dev/zero\")", "(literal \"/dev/tty\")", "(literal \"/dev/ptmx\")", "(regex #\"^/dev/fd/\")", "(regex #\"^/dev/ttys\")"].map(str::to_owned));
    let mut kept: Vec<PathBuf> = locked.iter().map(|p| real(p)).collect();
    if let Some(home) = home {
        let home = real(home);
        allow.push(format!("(regex #\"^{}/\\.\")", regex_escaped(&home.to_string_lossy())));
        allow.push(format!("(subpath {})", quoted(&home.join("Library"))));
        kept.extend(HOME_CLOSED.iter().map(|c| home.join(c)));
    }
    let mut out = String::from("(version 1)\n(allow default)\n(deny file-write*)\n");
    out.push_str(&format!("(allow file-write*\n  {})\n", allow.join("\n  ")));
    if !closed.is_empty() {
        // The last rule that matches decides, so these close what the rules before them open.
        out.push_str(&format!("(deny file-write*\n  {})\n", subpaths(closed)));
    }
    if !work.is_empty() {
        // The folders the agent works in may lie inside a closed one (the server's data folder).
        out.push_str(&format!("(allow file-write*\n  {})\n", subpaths(work)));
    }
    let real_closed: Vec<PathBuf> = closed.iter().map(|p| real(p)).collect();
    let mut last: Vec<String> = kept.iter().map(|p| format!("(subpath {})", quoted(p))).collect();
    last.extend(above(&[real_closed, kept].concat()).iter().map(|p| format!("(literal {})", quoted(p))));
    if !last.is_empty() {
        // After the work folders, so a working folder that is the home, or holds a kept folder, opens none of them.
        out.push_str(&format!("(deny file-write*\n  {})\n", last.join("\n  ")));
    }
    out
}

/// The program and arguments that start `bin args` for `setup`: inside the profile on macOS when the agent is held
/// by a gate, as they are otherwise. `account` is the folder of the added account the agent runs on, which it writes in,
/// as it does in the folder of the chat's own OpenCode database.
pub fn wrap(agent: &str, bin: &Path, args: &[&str], setup: &ChatSetup, account: Option<&Path>) -> (PathBuf, Vec<String>) {
    let plain = (bin.to_owned(), args.iter().map(|a| (*a).to_owned()).collect());
    if !cfg!(target_os = "macos") || setup.permissions.is_none() || setup.whole_computer || SANDBOXES_ITSELF.contains(&agent) || !Path::new(SANDBOX_EXEC).exists() {
        return plain;
    }
    let mut open = vec![PathBuf::from("/private/tmp"), PathBuf::from("/private/var/folders")];
    if let Some(tmp) = std::env::var_os("TMPDIR") {
        open.push(PathBuf::from(tmp));
    }
    // Inside the server's data, which is closed; opened as the work folders are.
    let own_db = setup.opencode_db.as_deref().and_then(Path::parent);
    let mut work: Vec<PathBuf> = account.into_iter().chain(own_db).map(Path::to_path_buf).collect();
    if !setup.read_only {
        work.push(setup.workdir.clone());
        work.extend(setup.extra_dirs.iter().cloned());
    }
    let closed: Vec<PathBuf> = [&setup.private_dir, &setup.server_dir].into_iter().filter(|p| !p.as_os_str().is_empty()).cloned().collect();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut wrapped = vec!["-p".to_owned(), profile(&open, &work, &closed, &setup.locked_dirs, home.as_deref()), bin.to_string_lossy().into_owned()];
    wrapped.extend(plain.1);
    (PathBuf::from(SANDBOX_EXEC), wrapped)
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn the_folders_above_a_closed_one_are_kept_where_they_are_but_not_what_is_in_them() {
        let above_data = above(&[PathBuf::from("/Users/a/Library/Application Support/orb")]);
        let want: Vec<PathBuf> = ["/Users", "/Users/a", "/Users/a/Library", "/Users/a/Library/Application Support"].map(PathBuf::from).to_vec();
        assert_eq!(above_data, want, "every folder above it but the root");
        let p = profile(&[], &[], &[PathBuf::from("/nonexistent/data")], &[], None);
        assert!(p.contains("(literal \"/nonexistent\")") && !p.contains("(literal \"/\")"), "{p}");
    }

    #[test]
    fn a_working_folder_that_is_the_home_does_not_open_its_start_files() {
        let home = PathBuf::from("/nonexistent/home");
        let p = profile(&[], std::slice::from_ref(&home), &[], &[], Some(&home));
        let (work, ssh) = (p.rfind("(allow file-write*\n  (subpath \"/nonexistent/home\")").unwrap(), p.rfind("(subpath \"/nonexistent/home/.ssh\")").unwrap());
        assert!(work < ssh, "the closed files come after the working folder: {p}");
        for start in [".zlogout", ".bash_login", ".config/fish", ".local/bin"] {
            assert!(p.contains(&format!("(subpath \"/nonexistent/home/{start}\")")), "{start}: {p}");
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_command_in_the_profile_writes_only_where_it_may() {
        let dir = tempfile::tempdir().unwrap();
        let server = dir.path().join("server");
        let (work, outside) = (server.join("bots/b1"), dir.path().join("outside"));
        let locked = work.join("kept");
        for d in [&work, &outside, &locked] {
            std::fs::create_dir_all(d).unwrap();
        }
        let p = profile(&[], std::slice::from_ref(&work), std::slice::from_ref(&server), std::slice::from_ref(&locked), None);
        let writes = |to: &Path| {
            std::process::Command::new(SANDBOX_EXEC)
                .args(["-p", &p, "/bin/sh", "-c", "echo x > \"$0\""])
                .arg(to)
                .status()
                .unwrap()
                .success()
        };
        assert!(writes(&work.join("a.txt")), "its working folder");
        assert!(!writes(&outside.join("a.txt")), "nowhere else");
        assert!(!writes(&locked.join("a.txt")), "nor in a folder kept as it is");
        assert!(!writes(&server.join("openrustbot.sqlite")), "nor in the server's data around its folder");
        assert!(!outside.join("a.txt").exists() && !locked.join("a.txt").exists());
        // A terminal opens inside it (an agent runs commands in one).
        let pty = std::process::Command::new(SANDBOX_EXEC).args(["-p", &p, "/usr/bin/python3", "-c", "import pty; pty.openpty()"]).output().unwrap();
        assert!(pty.status.success(), "a pseudo-terminal opens: {}", String::from_utf8_lossy(&pty.stderr));
        // Reading stays open.
        std::fs::write(outside.join("r.txt"), "hi").unwrap();
        let read = std::process::Command::new(SANDBOX_EXEC).args(["-p", &p, "/bin/cat"]).arg(outside.join("r.txt")).output().unwrap();
        assert_eq!(read.stdout, b"hi");
    }

    #[test]
    fn the_home_folder_is_open_only_for_settings_and_caches() {
        let p = profile(&[], &[], &[], &[], Some(Path::new("/Users/a.b")));
        assert!(p.contains("(regex #\"^/Users/a\\.b/\\.\")") && p.contains("(subpath \"/Users/a.b/Library\")"), "{p}");
        assert!(p.contains("(subpath \"/Users/a.b/.ssh\")") && p.contains("(subpath \"/Users/a.b/Library/LaunchAgents\")"), "{p}");
        let full = ChatSetup { permissions: None, ..Default::default() };
        assert_eq!(wrap("opencode", Path::new("/bin/agent"), &["--acp"], &full, None).0, PathBuf::from("/bin/agent"), "full access runs as it is");
        let whole = ChatSetup { permissions: Some(crate::Gate(std::sync::Arc::new(Never))), whole_computer: true, ..Default::default() };
        assert_eq!(wrap("opencode", Path::new("/bin/agent"), &["--acp"], &whole, None).0, PathBuf::from("/bin/agent"), "the whole computer runs as it is");
        let gated = ChatSetup { permissions: Some(crate::Gate(std::sync::Arc::new(Never))), ..Default::default() };
        assert_eq!(wrap("gemini", Path::new("/bin/agent"), &[], &gated, None).0, PathBuf::from("/bin/agent"), "it sandboxes itself");
        assert_eq!(wrap("opencode", Path::new("/bin/agent"), &[], &gated, None).0, PathBuf::from(SANDBOX_EXEC));
        // An added account's sign-in is in the server's data, which is closed otherwise.
        let account = tempfile::tempdir().unwrap();
        let (_, args) = wrap("opencode", Path::new("/bin/agent"), &[], &gated, Some(account.path()));
        let name = account.path().file_name().unwrap().to_str().unwrap();
        assert!(args.iter().any(|a| a.contains(name)), "{args:?}");
    }

    #[test]
    fn an_agent_that_is_held_writes_its_own_database_but_nothing_else_of_the_chats() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("server/private/chat");
        let db = private.join("opencode/opencode.db");
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        let gate = Some(crate::Gate(std::sync::Arc::new(Never)));
        let setup = ChatSetup { permissions: gate, private_dir: private.clone(), server_dir: dir.path().join("server"), workdir: dir.path().join("work"), opencode_db: Some(db.clone()), ..Default::default() };
        let writes = |to: &Path| {
            let (bin, args) = wrap("opencode", Path::new("/bin/sh"), &["-c", "echo x > \"$0\"", &to.to_string_lossy()], &setup, None);
            std::process::Command::new(bin).args(args).status().unwrap().success()
        };
        assert!(writes(&db));
        assert!(!writes(&private.join("opencode-database")), "what tells where the session is");
    }

    struct Never;
    impl crate::PermissionGate for Never {
        fn decide(&self, _: crate::PermissionRequest) -> crate::DecisionFuture {
            Box::pin(async { crate::Decision::Deny(String::new()) })
        }
    }
}
