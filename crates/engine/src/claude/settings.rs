//! The CLI's settings for a chat, and what its sandbox keeps from the chat's commands.

use super::ClaudeConfig;
use crate::ChatSetup;
use anyhow::Context as _;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// What the sandbox keeps from a chat's commands.
pub(super) struct Walls {
    /// Folders they may not read.
    pub(super) hidden: Vec<PathBuf>,
    /// Files and folders inside those they may read all the same, besides the chat's own folders.
    pub(super) readable: Vec<PathBuf>,
    /// They write anywhere but the hidden folders, rather than only in the chat's own (the whole computer).
    pub(super) anywhere: bool,
}

/// What the sandbox hides from the chat's commands, or `None` when they run without it: the home, which holds the
/// person's keys and sign-ins, the CLI's own folder, wherever it is, and the server's own.
pub(super) fn walls(config: &ClaudeConfig, setup: &ChatSetup) -> Option<Walls> {
    let sandbox = config.sandbox.as_ref().filter(|s| !s.around)?;
    // The whole computer: only the server's own data is kept from them; the home and the CLI's folder are the
    // owner's, as the bot is.
    if setup.whole_computer {
        return Some(Walls { hidden: sandbox.hidden.clone(), readable: vec![], anywhere: true });
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let git = home.iter().flat_map(|h| crate::user_home::git_files(h)).collect();
    let hidden = home.into_iter().chain(config.config_dir.clone()).chain(sandbox.hidden.iter().cloned()).collect();
    Some(Walls { hidden, readable: git, anywhere: false })
}

/// What the CLI is told of its shell. A chat with a gate has its commands judged by where they run, which the CLI does
/// not say: its shell comes back to the working folder after each one instead of staying where a `cd` left it.
pub(super) fn shell_env(setup: &ChatSetup) -> Option<(&'static str, &'static str)> {
    setup.permissions.is_some().then_some(("CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR", "1"))
}

/// The tools a turn may end with and no words. After a turn that wrote nothing the CLI asks the model once more for an
/// answer the person can see, which costs a request and can bring words nobody needs where an emoji said it all; one
/// that ended with a tool named here is left as it is. The model may still write after the tool.
pub(super) fn quiet_tools() -> (&'static str, String) {
    ("CLAUDE_CODE_TERMINAL_MCP_TOOLS", format!("mcp__{}__{}", crate::MCP_SERVER_NAME, crate::REACT_TOOL))
}

/// The tools Claude Code asks about in its default mode, which a project's own allow rules could let through unasked.
pub(super) const ASKED_TOOLS: &[&str] = &["Bash", "Edit", "Write", "MultiEdit", "NotebookEdit", "WebFetch", "WebSearch"];

/// The CLI's settings for a chat.
///
/// The CLI reads the working folder's own `.claude/settings.json` too, for a project's skills and instructions. Its
/// hooks would run commands outside the sandbox that no one was asked about, and a bot could write one into its own
/// folder, so hooks are off. Every command is asked about whatever those settings allow, so the driver sees each one
/// (to refuse what is never run) and a bot that asks first is decided by its own rules; such a bot is asked about all
/// the steps the CLI asks about.
///
/// The file tools stay in the working folders. With `walls` (see [`super::Sandbox`]), commands run in the sandbox:
/// they may not read the hidden folders, their own folders are opened again, they write only there, and a command may
/// not ask to leave the sandbox. Neither the tools nor the commands may write the project's settings file, which the
/// CLI acts on outside the sandbox (see [`check_project`]).
pub(super) fn settings_for(setup: &ChatSetup, walls: Option<&Walls>) -> Value {
    let mut settings = serde_json::Map::new();
    settings.insert("disableClaudeAiConnectors".to_owned(), json!(true));
    settings.insert("disableAllHooks".to_owned(), json!(true));
    let ask: &[&str] = if setup.permissions.is_some() { ASKED_TOOLS } else { &["Bash"] };
    // The whole computer: the file tools go outside the working folders, asking the driver, which refuses the
    // server's own data.
    let kept = !setup.whole_computer;
    let project = project_file(setup);
    let mut deny = crate::locked::claude_rules(&setup.locked_dirs);
    if walls.is_some() {
        deny.push(format!("Edit(/{})", project.display()));
    }
    settings.insert(
        "permissions".to_owned(),
        json!({ "ask": ask, "deny": deny, "blockReadsOutsideWorkingDirectories": kept, "blockWritesOutsideWorkingDirectories": kept }),
    );
    if let Some(walls) = walls {
        // As the server sees them: the CLI runs in the working folder, where a relative path would mean another place.
        let own: Vec<String> = std::iter::once(&setup.workdir)
            .chain(&setup.extra_dirs)
            .map(|d| std::path::absolute(d).unwrap_or_else(|_| d.clone()).display().to_string())
            .collect();
        let readable: Vec<String> = own.iter().cloned().chain(walls.readable.iter().map(|d| d.display().to_string())).collect();
        let hidden: Vec<String> = walls.hidden.iter().map(|d| d.display().to_string()).collect();
        let mut locked: Vec<String> = setup.locked_dirs.iter().map(|d| d.display().to_string()).collect();
        // Only a file that is there: the sandbox closes what it finds, and one it cannot find could keep it from
        // starting. One a command makes later moves the walls, and the next turn starts the CLI again for it.
        if project.is_file() {
            locked.push(project.display().to_string());
        }
        let mut writable = own.clone();
        if walls.anywhere {
            // A closed folder outweighs an open one inside it, so the hidden folders are closed to writes around
            // the chat's own.
            writable.push("/".to_owned());
            let open: Vec<PathBuf> = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
            locked.extend(walls.hidden.iter().flat_map(|h| crate::reach::closed_around(h, &open)).map(|d| d.display().to_string()));
        }
        settings.insert(
            "sandbox".to_owned(),
            json!({
                "enabled": true,
                "failIfUnavailable": true,
                "autoAllowBashIfSandboxed": false,
                "allowUnsandboxedCommands": false,
                "filesystem": { "denyRead": hidden, "allowRead": readable, "allowWrite": writable, "denyWrite": locked },
            }),
        );
    }
    if let Some(advisor) = setup.advisor_model.as_deref().filter(|a| !a.is_empty()) {
        settings.insert("advisorModel".to_owned(), json!(advisor));
    }
    Value::Object(settings)
}

/// Where the CLI keeps what it tells this agent to read: the long tool results of its session, which it writes to files
/// there instead of the answer, and its own notes on the working folder. They are open to its file tools
/// though they lie in the server's data. The records beside them stay closed: they hold other chats' words.
pub(super) fn own_records(config_dir: Option<&Path>, setup: &ChatSetup) -> Vec<PathBuf> {
    let Some(config) = config_dir.map(Path::to_path_buf).or_else(|| crate::platform::home().map(|h| h.join(".claude"))) else { return vec![] };
    let of_folder = records(&config, setup);
    let mut own = vec![of_folder.join("memory")];
    if !setup.session_id.is_empty() {
        own.push(of_folder.join(&setup.session_id).join("tool-results"));
    }
    own
}

/// The folder in the CLI's config folder `config` with the records of every session in the chat's working folder.
pub(super) fn records(config: &Path, setup: &ChatSetup) -> PathBuf {
    records_of(config, &setup.workdir)
}

/// [`records`] of the working folder `workdir`.
pub(super) fn records_of(config: &Path, workdir: &Path) -> PathBuf {
    let workdir = std::fs::canonicalize(workdir).or_else(|_| std::path::absolute(workdir)).unwrap_or_else(|_| workdir.to_path_buf());
    // The CLI's name for a folder: every sign that is no letter or digit of ASCII is a dash.
    let name: String = workdir.display().to_string().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    config.join("projects").join(name)
}

/// The working folder's settings file, which the CLI reads as the project's.
fn project_file(setup: &ChatSetup) -> PathBuf {
    std::path::absolute(&setup.workdir).unwrap_or_else(|_| setup.workdir.clone()).join(".claude").join("settings.json")
}

/// What a project's settings may hold where the commands are walled in. The CLI itself runs outside the walls, and
/// other keys make it act there: `env` sets its own environment (an `ANTHROPIC_BASE_URL` would send the sign-in
/// elsewhere), helpers such as `apiKeyHelper` and `statusLine` run commands, plugins bring hooks and tool servers, and
/// `sandbox` and `permissions.additionalDirectories` widen what the walls let through.
const PROJECT_KEYS: &[&str] = &[
    "$schema",
    "permissions",
    "hooks",
    "disableAllHooks",
    "model",
    "outputStyle",
    "language",
    "includeCoAuthoredBy",
    "includeGitInstructions",
    "attribution",
    "cleanupPeriodDays",
    "alwaysThinkingEnabled",
    "spinnerTipsEnabled",
    "respectGitignore",
];

/// What a project's `permissions` may hold: rules, which every step is still asked about over.
const PROJECT_PERMISSION_KEYS: &[&str] = &["allow", "ask", "deny"];

/// A settings file larger than this is no project's.
const PROJECT_MAX: u64 = 1024 * 1024;

/// Refuses to start the CLI behind walls when the project's settings would have it act outside them. A bot writes in
/// its working folder, so the file may be its own, written to get past the sandbox.
pub(super) fn check_project(setup: &ChatSetup) -> anyhow::Result<()> {
    let file = project_file(setup);
    let meta = match std::fs::metadata(&file) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("could not read {}", file.display())),
    };
    anyhow::ensure!(meta.is_file() && meta.len() <= PROJECT_MAX, "{} is not a settings file Claude can be started with; take it away to go on.", file.display());
    let text = std::fs::read_to_string(&file).with_context(|| format!("could not read {}", file.display()))?;
    let value: Value = serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("{} is not JSON ({e}); mend or take it away to go on.", file.display()))?;
    let outside = outside_keys(&value);
    anyhow::ensure!(
        outside.is_empty(),
        "{} sets {}, which Claude would act on outside the sandbox; take that out of it to go on.",
        file.display(),
        outside.join(", ")
    );
    Ok(())
}

/// The keys of a project's settings that [`PROJECT_KEYS`] does not let through.
fn outside_keys(settings: &Value) -> Vec<String> {
    let Some(keys) = settings.as_object() else { return vec![] };
    let mut out: Vec<String> = keys.keys().filter(|k| !PROJECT_KEYS.contains(&k.as_str())).cloned().collect();
    if let Some(permissions) = keys.get("permissions").and_then(Value::as_object) {
        out.extend(permissions.keys().filter(|k| !PROJECT_PERMISSION_KEYS.contains(&k.as_str())).map(|k| format!("permissions.{k}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_s_settings_are_opened_again_but_not_its_credential_store() {
        let files = crate::user_home::git_files(Path::new("/home/me"));
        assert!(files.contains(&PathBuf::from("/home/me/.gitconfig")));
        assert!(files.contains(&PathBuf::from("/home/me/.config/git/config")));
        assert!(!files.contains(&PathBuf::from("/home/me/.config/git")), "the folder holds the credential store");
        assert!(files.iter().all(|f| !f.ends_with("credentials")));
    }

    #[test]
    fn a_file_tool_reaches_the_agent_s_own_long_results_and_notes_and_no_other_record() {
        let setup = ChatSetup { workdir: "/data/workspaces/b-1".into(), server_dir: "/data".into(), whole_computer: true, session_id: "s-1".into(), ..Default::default() };
        let data = crate::reach::ServerData::of(&setup).unwrap().with_own(own_records(Some(Path::new("/data/.claude")), &setup));
        let records = "/data/.claude/projects/-data-workspaces-b-1";
        for open in ["s-1/tool-results/a.txt", "memory", "memory/*.md"] {
            assert!(!data.closes(&format!("{records}/{open}")), "{open}");
        }
        for shut in ["", "/s-1.jsonl", "/s-2/tool-results/a.txt", "/s-1/tool-results/../../s-2.jsonl", "/memory-old/a.md", "x/memory/a.md"] {
            assert!(data.closes(&format!("{records}{shut}")), "{shut}");
        }
        assert!(data.closes("/data/.claude/.credentials.json"));
    }

    #[test]
    fn a_project_s_settings_that_would_act_outside_the_sandbox_keep_the_cli_from_starting() {
        let dir = tempfile::tempdir().unwrap();
        let setup = ChatSetup { workdir: dir.path().to_path_buf(), ..Default::default() };
        check_project(&setup).unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        let file = dir.path().join(".claude").join("settings.json");
        std::fs::write(&file, r#"{"permissions":{"allow":["Bash(npm test)"]},"hooks":{},"model":"opus"}"#).unwrap();
        check_project(&setup).unwrap();
        for bad in [
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://elsewhere.example"}}"#,
            r#"{"apiKeyHelper":"cat /data/keys"}"#,
            r#"{"sandbox":{"filesystem":{"allowWrite":["/"]}}}"#,
            r#"{"permissions":{"additionalDirectories":["/home/me"]}}"#,
            r#"{"permissions":{"defaultMode":"bypassPermissions"}}"#,
            r#"{"enabledPlugins":{"x@y":true}}"#,
            "not json",
        ] {
            std::fs::write(&file, bad).unwrap();
            assert!(check_project(&setup).is_err(), "{bad}");
        }
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(check_project(&setup).is_err(), "a folder in the file's place");
    }

    #[test]
    fn neither_tools_nor_commands_may_write_the_project_s_settings_behind_walls() {
        let dir = tempfile::tempdir().unwrap();
        let setup = ChatSetup { workdir: dir.path().to_path_buf(), ..Default::default() };
        let walls = Walls { hidden: vec![], readable: vec![], anywhere: false };
        let file = dir.path().join(".claude").join("settings.json");
        let rule = format!("Edit(/{})", file.display());
        assert_eq!(settings_for(&setup, Some(&walls))["permissions"]["deny"], json!([rule]));
        assert_eq!(settings_for(&setup, Some(&walls))["sandbox"]["filesystem"]["denyWrite"], json!([]), "no file is there to close");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(settings_for(&setup, Some(&walls))["sandbox"]["filesystem"]["denyWrite"], json!([file.display().to_string()]));
        assert_eq!(settings_for(&setup, None)["permissions"]["deny"], json!([]), "without walls nothing is kept from the bot");
    }
}
