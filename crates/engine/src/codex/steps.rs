//! What a step of the agent may do: the requests Codex makes asking whether one may run, each answered so no turn
//! waits on it, and the folders its sandbox keeps read-only. See the module above for when each is asked.

use super::Codex;
use crate::{Decision, PermissionRequest, answer_later};
use serde_json::{Value, json};

/// The name of the permission profile a thread with folders kept as they are runs under.
const PROFILE: &str = "openrustbot";

impl Codex {
    /// A request of the agent's. Every one is answered, so no turn waits on it; what asks for leaving the sandbox
    /// or for a person is refused.
    pub(super) fn answer(&mut self, method: &str, id: Value, params: &Value) {
        // A change in a folder the person keeps as it is goes no further, whoever would have let it through.
        if self.changes_locked(method, params) {
            tracing::info!(method, "codex asked to change a folder kept as it is; refused");
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": "decline" } }));
            return;
        }
        // The file tools of a chat that reaches the whole computer are still kept from the server's own data
        // (`crate::reach`).
        if self.changes_data(method, params) {
            tracing::info!(method, "codex asked to change the server's own data; refused");
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": "decline" } }));
            return;
        }
        // Before anyone is asked: a person must not be able to let through what is never run, nor a command the card
        // cannot show them where nothing but their answer holds it.
        if self.never_runs(method, params) {
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": "decline" } }));
            return;
        }
        if self.ask_gate(method, &id, params) {
            // The question may wait on a person, who sees the step it is about.
            self.tell_held();
            return;
        }
        let result = match method {
            // What is never run was refused above.
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" if self.floor_only() => Ok(json!({ "decision": "accept" })),
            "item/commandExecution/requestApproval" => {
                tracing::info!(command = %params["command"], "codex asked to run a command outside its sandbox; refused");
                Ok(json!({ "decision": "decline" }))
            }
            "item/fileChange/requestApproval" => {
                tracing::info!(root = %params["grantRoot"], "codex asked to change files outside its folder; refused");
                Ok(json!({ "decision": "decline" }))
            }
            "item/permissions/requestApproval" => {
                tracing::info!(reason = %params["reason"], "codex asked for more permissions; refused");
                Ok(json!({ "permissions": {}, "scope": "turn" }))
            }
            // Codex's own question reaches no one here; each is answered with where to ask it so the person sees it.
            "item/tool/requestUserInput" => Ok(unasked_questions(params)),
            // A tool of the server's own asking whether it may run is answered yes; anything else a server asks
            // is a form for a person.
            "mcpServer/elicitation/request" => {
                let ours = params["serverName"].as_str().is_some_and(|s| self.server_names().iter().any(|n| n == s));
                let approval = params.pointer("/_meta/codex_approval_kind").and_then(Value::as_str) == Some("mcp_tool_call");
                Ok(json!({ "action": if ours && approval { "accept" } else { "decline" } }))
            }
            "item/tool/call" => Ok(json!({ "success": false, "errorMessage": "This chat has no client tools." })),
            "applyPatchApproval" | "execCommandApproval" => Ok(json!({ "decision": "denied" })),
            _ => Err(json!({ "code": -32601, "message": format!("method not found: {method}") })),
        };
        let reply = match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        self.send(reply);
    }

    /// Whether a request is to run a command that is never run ([`crate::safety::Floor`]). One that does not say its
    /// command cannot be checked, so it is taken for one where Codex runs without its own sandbox.
    fn never_runs(&self, method: &str, params: &Value) -> bool {
        if method != "item/commandExecution/requestApproval" {
            return false;
        }
        let Some(command) = crate::locked::command_text(&params["command"]) else {
            let bare = !self.config.own_sandbox || self.setup.whole_computer;
            if bare {
                tracing::warn!("refused a command codex did not name");
            }
            return bare;
        };
        let never = crate::safety::Floor::of(&self.setup).refuses(&command).is_some();
        if never {
            tracing::warn!(command, "refused a command that is never run");
        }
        never
    }

    /// Whether this bot's commands have nothing around them but the container or the whole computer and nobody to
    /// ask: full access, no sandbox of Codex's own or one that reaches everywhere. Its commands are asked about so the
    /// ones never run can be refused (see the module).
    pub(super) fn floor_only(&self) -> bool {
        (!self.config.own_sandbox || self.setup.whole_computer) && !self.setup.read_only && self.setup.permissions.is_none()
    }

    /// With a gate, the requests that ask whether a step may run are its to decide, whenever it decides; the rest
    /// are answered as without one. Whether this was one of them.
    fn ask_gate(&mut self, method: &str, id: &Value, params: &Value) -> bool {
        let (Some(gate), Some(process)) = (&self.setup.permissions, &self.process) else { return false };
        // A bot that may only look, with no sandbox of Codex's own, is held only by these being refused: a person
        // must not be able to let a command or a change through.
        let step = matches!(method, "item/commandExecution/requestApproval" | "item/fileChange/requestApproval");
        if step && self.setup.read_only && !self.config.own_sandbox {
            return false;
        }
        let (request, accept): (PermissionRequest, fn(&Decision) -> Value) = match method {
            "item/commandExecution/requestApproval" => (
                PermissionRequest {
                    tool: "Bash".into(),
                    command: crate::locked::command_text(&params["command"]),
                    input: json!({ "cwd": params["cwd"] }),
                    summary: params["reason"].as_str().map(str::to_owned),
                },
                |d| json!({ "decision": if *d == Decision::Allow { "accept" } else { "decline" } }),
            ),
            "item/fileChange/requestApproval" => {
                let files = params["itemId"].as_str().and_then(|i| self.edits.get(i)).cloned().unwrap_or_default();
                let summary = params["reason"].as_str().map(str::to_owned).or_else(|| params["grantRoot"].as_str().map(|r| format!("Write access to {r}")));
                (
                    PermissionRequest { tool: "Edit".into(), command: None, input: json!({ "paths": files }), summary },
                    |d| json!({ "decision": if *d == Decision::Allow { "accept" } else { "decline" } }),
                )
            }
            // One of the server's own tools is allowed as always; any other server's tool is the person's to allow.
            "mcpServer/elicitation/request" if params.pointer("/_meta/codex_approval_kind").and_then(Value::as_str) == Some("mcp_tool_call") => {
                let server = params["serverName"].as_str().unwrap_or("mcp");
                if self.server_names().iter().any(|n| n == server) && server == crate::MCP_SERVER_NAME {
                    return false;
                }
                let tool = params.pointer("/_meta/tool_name").and_then(Value::as_str).or_else(|| params.pointer("/_meta/tool").and_then(Value::as_str)).unwrap_or("tool");
                let summary = params.get("message").and_then(Value::as_str).or_else(|| params.pointer("/_meta/tool_title").and_then(Value::as_str)).map(str::to_owned);
                (
                    PermissionRequest { tool: format!("mcp__{server}__{tool}"), command: None, input: params.pointer("/_meta/tool_params").cloned().unwrap_or_default(), summary },
                    |d| json!({ "action": if *d == Decision::Allow { "accept" } else { "decline" } }),
                )
            }
            _ => return false,
        };
        let id = id.clone();
        answer_later(gate, request, process.to_cli.clone(), move |d| json!({ "jsonrpc": "2.0", "id": id, "result": accept(&d) }));
        true
    }

    /// Whether a file change of a chat that reaches the whole computer would change the server's own data. One that does
    /// not say what it changes is taken to. A command is not judged by its words ([`crate::reach`]).
    fn changes_data(&self, method: &str, params: &Value) -> bool {
        if method != "item/fileChange/requestApproval" {
            return false;
        }
        let Some(data) = crate::reach::ServerData::of(&self.setup) else { return false };
        let Some(files) = self.edited(params) else { return true };
        let cwd = params["cwd"].as_str().map(std::path::PathBuf::from).unwrap_or_else(|| self.setup.workdir.clone());
        files.iter().map(|f| cwd.join(f)).chain(params["grantRoot"].as_str().map(std::path::PathBuf::from)).any(|f| data.closes(&f.display().to_string()))
    }

    /// Whether a step would change a folder the person keeps as it is. One that does not say what it changes or runs
    /// is taken to.
    fn changes_locked(&self, method: &str, params: &Value) -> bool {
        let locked = &self.setup.locked_dirs;
        if locked.is_empty() {
            return false;
        }
        let cwd = params["cwd"].as_str().map(std::path::PathBuf::from).unwrap_or_else(|| self.setup.workdir.clone());
        match method {
            "item/fileChange/requestApproval" => match self.edited(params) {
                Some(files) => crate::locked::file_change_reaches(&cwd, locked, &files, params["grantRoot"].as_str()),
                None => true,
            },
            "item/commandExecution/requestApproval" => match crate::locked::command_text(&params["command"]) {
                Some(command) => locked.iter().any(|d| crate::locked::command_names(&cwd, d, &command)),
                None => true,
            },
            _ => false,
        }
    }

    /// The files the file change a request is about names, when its item was told.
    fn edited(&self, params: &Value) -> Option<Vec<String>> {
        params["itemId"].as_str().and_then(|i| self.edits.get(i)).cloned()
    }

    fn server_names(&self) -> Vec<String> {
        self.setup.mcp.iter().flat_map(|m| m.servers().into_iter().map(|(name, _)| name)).collect()
    }

    /// Whether the thread runs under the profile: Codex holds the bot's commands in its own `workspace-write`
    /// sandbox (not a bot that only looks, nor one that reaches the whole computer), and the bot keeps folders.
    fn kept_in_profile(&self) -> bool {
        self.config.own_sandbox && !self.setup.read_only && !self.setup.whole_computer && !self.setup.locked_dirs.is_empty()
    }

    /// Why a thread Codex opened is not used: it does not run under the profile it was given, as a Codex from before
    /// profiles would, and its sandbox would let the bot write in the folders it keeps. Steps the sandbox lets
    /// through are never asked about, so nothing else would stop them.
    pub(super) fn profile_not_taken(&self, response: &Value) -> Option<&'static str> {
        let taken = response.pointer("/result/activePermissionProfile/id").and_then(Value::as_str) == Some(PROFILE);
        (self.kept_in_profile() && !taken).then_some("This Codex does not keep the folders this bot keeps as they are read-only in its sandbox; update Codex.")
    }

    /// Gives the thread a permission profile of its own in place of the `workspace-write` sandbox, where it is kept
    /// in one: the same folders written in and the network on, with the folders the person keeps as they are only
    /// read. Codex takes the profile only for a thread that names no sandbox of its own.
    pub(super) fn keep_locked(&self, params: &mut Value) {
        if !self.kept_in_profile() {
            return;
        }
        let mut filesystem = serde_json::Map::new();
        for dir in &self.setup.extra_dirs {
            filesystem.insert(dir.display().to_string(), json!("write"));
        }
        for dir in &self.setup.locked_dirs {
            filesystem.insert(dir.display().to_string(), json!("read"));
        }
        if let Some(fields) = params.as_object_mut() {
            fields.remove("sandbox");
        }
        if let Some(config) = params.get_mut("config").and_then(Value::as_object_mut) {
            config.remove("sandbox_workspace_write");
            config.insert("default_permissions".into(), json!(PROFILE));
            config.insert("permissions".into(), json!({ PROFILE: { "extends": ":workspace", "filesystem": filesystem, "network": { "enabled": true } } }));
        }
    }
}

/// What a question Codex asks through its own tool is answered with: no one sees it here, so the answer says where to
/// ask instead, the server's `ask_user` tool, which shows it to the person, or the answer itself.
const UNASKED: &str = "No one sees this question here. Ask it with the ask_user tool of openrustbot if you have it, which shows it \
to the person; otherwise ask it in your answer, or decide yourself and say what you chose.";

fn unasked_questions(params: &Value) -> Value {
    let answers: serde_json::Map<String, Value> = params
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|q| q.get("id").and_then(Value::as_str))
        .map(|id| (id.to_owned(), json!({ "answers": [UNASKED] })))
        .collect();
    json!({ "answers": answers })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChatSetup;
    use crate::codex::CodexConfig;

    #[test]
    fn codex_s_own_questions_are_each_told_where_to_ask_instead() {
        let params = json!({ "isBlocking": true, "itemId": "i", "threadId": "t", "turnId": "u",
            "questions": [{ "id": "q1", "header": "H", "question": "Which?" }, { "id": "q2", "header": "H", "question": "Why?" }] });
        let answer = super::unasked_questions(&params);
        assert_eq!(answer["answers"]["q1"]["answers"][0], super::UNASKED);
        assert_eq!(answer["answers"].as_object().unwrap().len(), 2);
        assert_eq!(super::unasked_questions(&json!({})), json!({ "answers": {} }));
    }

    #[test]
    fn a_file_change_reaching_a_kept_folder_by_a_detour_or_a_wider_root_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().to_path_buf();
        let docs = work.join("docs");
        std::fs::create_dir_all(work.join("src")).unwrap();
        std::fs::create_dir_all(&docs).unwrap();
        let mut c = Codex::new(CodexConfig::default(), ChatSetup { workdir: work.clone(), locked_dirs: vec![docs.clone()], ..Default::default() });
        let change = |c: &mut Codex, files: &[&str], root: Option<&str>| {
            c.edits.insert("i".into(), files.iter().map(|f| (*f).to_owned()).collect());
            let mut params = json!({ "itemId": "i", "cwd": work.display().to_string() });
            if let Some(r) = root {
                params["grantRoot"] = json!(r);
            }
            c.changes_locked("item/fileChange/requestApproval", &params)
        };
        assert!(change(&mut c, &["src/../docs/a.md"], None));
        assert!(change(&mut c, &["docs/a.md"], None));
        assert!(!change(&mut c, &["src/a.rs"], None));
        assert!(change(&mut c, &["src/a.rs"], Some(&work.display().to_string())), "a root around the kept folder");
        assert!(change(&mut c, &["src/a.rs"], Some(&docs.join("sub").display().to_string())), "a root inside it");
        assert!(!change(&mut c, &["src/a.rs"], Some(&work.join("src").display().to_string())));
        // A change whose files were never told cannot be checked, so it is taken to reach the kept folder.
        c.edits.clear();
        assert!(c.changes_locked("item/fileChange/requestApproval", &json!({ "itemId": "unknown", "cwd": work.display().to_string() })));
        assert!(c.changes_locked("item/commandExecution/requestApproval", &json!({ "itemId": "c", "cwd": work.display().to_string() })));
    }
}
