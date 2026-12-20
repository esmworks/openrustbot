//! Folders the person keeps as they are, held by Codex's own sandbox.
//!
//! Codex's `workspace-write` sandbox lets a command write anywhere in the bot's folders, a kept folder inside them
//! too, and a command's words are no proof of where it writes (`cd`, a variable, a script it wrote). So where Codex
//! holds a bot's commands in its own sandbox and the bot keeps folders, the thread runs under a permissions profile
//! of the server's instead: the computer can be read, the bot's folders and the temporary ones written in as before,
//! and each kept folder only read. A thread that does not report the profile as its own is not used.

use crate::ChatSetup;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The name of the server's profile in a thread's settings.
pub const PROFILE: &str = "openrustbot";

/// Whether a thread runs under the profile: Codex holds the bot's commands in its own sandbox, which may write in the
/// bot's folders (not a bot that only looks, nor one that reaches the whole computer), and the bot keeps folders.
pub fn applies(own_sandbox: bool, setup: &ChatSetup) -> bool {
    own_sandbox && !setup.whole_computer && !setup.read_only && !setup.locked_dirs.is_empty()
}

/// Puts a `thread/start` or `thread/resume` under the profile where it [`applies`]: its settings join the thread's,
/// and the sandbox mode, which would be taken in place of them, is left out.
pub fn put(params: &mut Value, own_sandbox: bool, setup: &ChatSetup) {
    let Some(Value::Object(set)) = applies(own_sandbox, setup).then(|| config(&setup.workdir, &setup.extra_dirs, &setup.locked_dirs)).flatten() else { return };
    if let Some(p) = params.as_object_mut() {
        p.remove("sandbox");
    }
    if let Some(config) = params.get_mut("config").and_then(Value::as_object_mut) {
        config.extend(set);
    }
}

/// Whether a step Codex asks about changes a folder the bot keeps as it is: a patch to a file in one, or a write
/// root around one, or a command naming one ([`crate::locked`]). `edits` holds each patch's files by its item.
pub fn request_changes(setup: &ChatSetup, edits: &HashMap<String, Vec<String>>, method: &str, params: &Value) -> bool {
    let locked = &setup.locked_dirs;
    if locked.is_empty() {
        return false;
    }
    let cwd = params["cwd"].as_str().map(PathBuf::from).unwrap_or_else(|| setup.workdir.clone());
    match method {
        "item/fileChange/requestApproval" => {
            let files = params["itemId"].as_str().and_then(|i| edits.get(i)).cloned().unwrap_or_default();
            crate::locked::file_change_reaches(&cwd, locked, &files, params["grantRoot"].as_str())
        }
        "item/commandExecution/requestApproval" => {
            let command = crate::locked::command_text(&params["command"]).unwrap_or_else(|| params["command"].to_string());
            locked.iter().any(|d| crate::locked::command_names(&cwd, d, &command))
        }
        _ => false,
    }
}

/// The settings that put a thread under the profile, to add to its `config`; none when the bot keeps no folder.
/// `workdir` and `extra` are written in as `workspace-write` lets, network on; `locked` only read, also inside them
/// (Codex applies the narrower entry).
pub fn config(workdir: &Path, extra: &[PathBuf], locked: &[PathBuf]) -> Option<Value> {
    if locked.is_empty() {
        return None;
    }
    let mut filesystem = serde_json::Map::new();
    for (key, access) in [(":root", "read"), (":workspace_roots", "write"), (":tmpdir", "write"), (":slash_tmp", "write")] {
        filesystem.insert(key.to_owned(), json!(access));
    }
    for dir in std::iter::once(workdir).chain(extra.iter().map(PathBuf::as_path)) {
        filesystem.insert(dir.display().to_string(), json!("write"));
    }
    // After the folders written in, so a kept folder that is one of them is still only read.
    for dir in locked {
        filesystem.insert(dir.display().to_string(), json!("read"));
    }
    Some(json!({
        "default_permissions": PROFILE,
        "permissions": { PROFILE: { "filesystem": filesystem, "network": { "enabled": true } } },
    }))
}

/// Whether a `thread/start` or `thread/resume` response says the thread runs under the server's profile.
pub fn holds(response: &Value) -> bool {
    response.pointer("/result/activePermissionProfile/id").and_then(Value::as_str) == Some(PROFILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_folders_are_only_read_and_the_bots_folders_written_in() {
        assert!(config(Path::new("/w"), &[], &[]).is_none(), "nothing kept: Codex's own sandbox as it is");
        let set = config(Path::new("/w"), &["/x".into()], &["/w/docs".into(), "/x".into()]).unwrap();
        assert_eq!(set["default_permissions"], PROFILE);
        let fs = &set["permissions"][PROFILE]["filesystem"];
        assert_eq!((fs[":root"].as_str(), fs[":tmpdir"].as_str(), fs["/w"].as_str()), (Some("read"), Some("write"), Some("write")));
        assert_eq!((fs["/w/docs"].as_str(), fs["/x"].as_str()), (Some("read"), Some("read")), "a kept folder beside the working one too");
        assert_eq!(set["permissions"][PROFILE]["network"]["enabled"], true);
        assert!(holds(&json!({ "result": { "activePermissionProfile": { "id": PROFILE } } })));
        assert!(!holds(&json!({ "result": { "sandbox": { "type": "workspaceWrite" } } })));
    }

    #[test]
    fn only_a_sandboxed_bot_that_writes_and_keeps_folders_runs_under_it() {
        let setup = ChatSetup { workdir: "/w".into(), locked_dirs: vec!["/w/docs".into()], ..Default::default() };
        let mut params = json!({ "sandbox": "workspace-write", "config": { "mcp_servers": {} } });
        put(&mut params, true, &setup);
        assert!(params.get("sandbox").is_none() && params["config"]["default_permissions"] == PROFILE, "{params}");
        assert!(params["config"].get("mcp_servers").is_some());
        for (own, setup) in [(false, setup.clone()), (true, ChatSetup { read_only: true, ..setup.clone() }), (true, ChatSetup { whole_computer: true, ..setup.clone() })] {
            let mut params = json!({ "sandbox": "x", "config": {} });
            put(&mut params, own, &setup);
            assert_eq!(params, json!({ "sandbox": "x", "config": {} }));
        }
    }
}
