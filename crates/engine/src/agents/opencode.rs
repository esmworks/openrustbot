//! How OpenCode is started: the settings that make it ask, and its program run beside a chat, for its sign-in.
//!
//! **Asking first.** OpenCode decides by its own settings what it asks about, and it reads those from several places:
//! the work folder, the person's own settings folder, an account's. A file in the work folder, which a bot writes
//! itself, could so switch its questions off. An asking bot is therefore started without the work folder's settings
//! and with an empty settings folder of the server's in place of the person's. Rules alone are not enough either, as
//! an agent's own rules come after them, so the questions are also forced by policies, of which the one read first
//! holds. The models and keys a person added in their own settings file are left out with it; sign-ins are not kept
//! there and stay.
//!
//! What still comes before these policies is what the signed-in account itself delivers. So the driver also watches:
//! a step that ran without a question ([`ran_unasked`]) ends the process and the turn.
//!
//! OpenCode ends its turn at a refusal, and has no way to be told the reason. A bot that asks first goes on after one,
//! so the driver tells it the reason itself and has it go on in the same turn ([`Refused`]).
//!
//! Left out for such a bot: helpers and automations, whose steps come when no turn runs and nobody reads the question,
//! and the tool that runs code calling other tools, which would hide which of them is called. So are the tools that
//! manage OpenCode itself or take the chat to another folder or machine, which mostly ask nothing, and its own question
//! to the person, which has nowhere to be answered: the server's tools ask with cards.

use super::{Agent, AgentsConfig, Phase, spec, walls};
use crate::{ChatSetup, Decision, DecisionFuture, End, Event, Gate, PermissionGate, PermissionRequest};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The first version whose questions were checked to hold with these settings.
const ASKS_SINCE: [u64; 3] = [2, 4, 4];

/// What runs without a question: reading inside the folder. A read outside it is asked about as such.
const FREE: [&str; 4] = ["read", "glob", "grep", "skill"];

/// What a bot that asks first does not get.
const LEFT_OUT: [&str; 7] = ["execute", "subagent", "question", "cd", "machine_*", "automation_*", "opencode_*"];

/// The settings folder of the server's own, made when it is not there. Nothing is ever written in it.
fn settings_dir(server_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = std::path::absolute(server_dir)?.join("agent-settings").join("opencode");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The settings folder for a chat that asks first; `None` for one that does not, which keeps the person's.
pub(super) fn asking_dir(setup: &ChatSetup) -> std::io::Result<Option<PathBuf>> {
    if setup.permissions.is_none() {
        return Ok(None);
    }
    let kept = if setup.server_dir.as_os_str().is_empty() { &setup.private_dir } else { &setup.server_dir };
    settings_dir(kept).map(Some)
}

/// Keeps out the settings of the work folder and of the person, which may name programs to run.
fn own_settings(dir: &Path) -> [(&'static str, OsString); 2] {
    [("OPENCODE_CONFIG_DIR", dir.as_os_str().to_owned()), ("OPENCODE_DISABLE_PROJECT_CONFIG", "1".into())]
}

/// The settings a chat's OpenCode is started with; `asking` is its settings folder when the bot asks first.
pub(super) fn env(asking: Option<&Path>) -> Vec<(&'static str, OsString)> {
    let Some(dir) = asking else {
        // OpenCode lets every step through unless its settings say to ask. What reaches outside the bot's folder is
        // made to ask, so the check in `allowed` sees it and refuses it; the person's own settings that allow it do
        // not apply when OpenCode is started with these. (OpenCode 2 reads `permissions`, 1 reads `permission`.)
        let rules = json!({
            "permission": { "external_directory": "ask" },
            "permissions": [{ "action": "external_directory", "resource": "*", "effect": "ask" }],
        });
        return vec![("OPENCODE_CONFIG_CONTENT", rules.to_string().into())];
    };
    let mut env = own_settings(dir).to_vec();
    env.push(("OPENCODE_CONFIG_CONTENT", asking_rules().to_string().into()));
    env
}

/// Where OpenCode keeps the sign-in of the added account it runs on, with the sessions made on it: a database of the
/// account's own. The rest of what it keeps in the home (its logs, what it downloaded) holds no sign-in.
pub(super) fn account_env(config: &AgentsConfig) -> Option<(&'static str, OsString)> {
    config.account.as_ref().map(|folder| ("OPENCODE_DB", folder.join("opencode.db").into()))
}

fn asking_rules() -> Value {
    let rule = |action: &str, resource: &str, effect: &str| json!({ "action": action, "resource": resource, "effect": effect });
    let (auto, tool) = ("experimental.tool.auto", "tool.use");
    // Of the permissions the last that matches holds.
    let mut permissions = vec![rule("*", "*", "ask")];
    permissions.extend(FREE.map(|action| rule(action, "*", "allow")));
    permissions.extend([rule("read", "*.env", "ask"), rule("read", "*.env.*", "ask"), rule("read", "*.env.example", "allow"), rule("external_directory", "*", "ask")]);
    permissions.extend(LEFT_OUT.map(|action| rule(action, "*", "deny")));
    // An answer kept as "always" would let later steps past the server.
    let mut policies = vec![rule(auto, "*", "deny"), rule("experimental.permission.save", "*", "deny")];
    policies.extend(FREE.map(|action| rule(auto, &format!("{action}:*"), "allow")));
    policies.extend(LEFT_OUT.map(|action| rule(tool, &format!("{action}:*"), "deny")));
    json!({ "permissions": permissions, "policies": policies })
}

/// Why the OpenCode that answered `initialize` with `result` may not run a bot that asks first: one older than the
/// version this was checked with, or one that does not say.
pub(super) fn cannot_ask(result: &Value) -> Option<String> {
    let version = result.pointer("/agentInfo/version").and_then(Value::as_str).unwrap_or("unknown");
    let parts: Vec<u64> = version.split(['.', '-', '+']).map_while(|p| p.parse().ok()).take(3).collect();
    let [a, b, c] = ASKS_SINCE;
    (parts.len() < 3 || parts.as_slice() < ASKS_SINCE.as_slice())
        .then(|| format!("This bot asks first, which needs OpenCode {a}.{b}.{c} or later; the server's is {version}."))
}

/// Whether a finished step (`call`, all that was said of it) is one that should have been asked about.
pub(super) fn ran_unasked(call: &Value) -> bool {
    let named = |key: &str| call.get(key).and_then(Value::as_str).unwrap_or_default();
    !matches!(named("kind"), "read" | "search") && !FREE.contains(&named("name"))
}

/// Titles a web search as the other agents do. OpenCode's title for one is the searched words alone, which the model
/// writes: they would pass for the tool's name, and the chat would not count as having read from outside.
pub(super) fn name_search(call: &mut Value) {
    if call.get("name").and_then(Value::as_str) != Some("websearch") {
        return;
    }
    let words = call.pointer("/rawInput/query").or(call.get("title")).and_then(Value::as_str).unwrap_or_default();
    let title = format!("Search the web: {words}");
    if let Some(call) = call.as_object_mut() {
        call.insert("kind".into(), "fetch".into());
        call.insert("title".into(), title.into());
    }
}

/// How often a turn goes on after a refusal: a bot that keeps asking for the same step is not let run for good.
const GOES_ON: u32 = 20;

/// The refusals of a turn since OpenCode was last told of them, and what its prompts so far have used.
#[derive(Default)]
pub(super) struct Refused {
    why: Arc<Mutex<Vec<String>>>,
    times: u32,
    used: std::collections::HashMap<String, u64>,
}

impl Refused {
    pub(super) fn add(&self, why: &str) {
        self.why.lock().unwrap_or_else(PoisonError::into_inner).push(why.to_owned());
    }

    /// `gate`, with its refusals written down here.
    pub(super) fn heard_by(&self, gate: &Gate) -> Gate {
        Gate(Arc::new(Heard { gate: gate.clone(), why: self.why.clone() }))
    }

    /// What the prompts before the running one used of `key`, a count of tokens.
    pub(super) fn used(&self, key: &str) -> u64 {
        self.used.get(key).copied().unwrap_or(0)
    }

    /// What OpenCode is told to go on with; `None` when nothing was refused or it was told often enough.
    fn told(&mut self) -> Option<String> {
        let why = std::mem::take(&mut *self.why.lock().unwrap_or_else(PoisonError::into_inner));
        if why.is_empty() || self.times >= GOES_ON {
            return None;
        }
        self.times += 1;
        Some(format!("The step you were about to take was refused and did not run: {}\nGo on without it, and do not look for another way to the same end.", why.join("\n")))
    }
}

struct Heard {
    gate: Gate,
    why: Arc<Mutex<Vec<String>>>,
}

impl PermissionGate for Heard {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        let (decided, why) = (self.gate.0.decide(request), self.why.clone());
        Box::pin(async move {
            let decision = decided.await;
            if let Decision::Deny(reason) = &decision {
                why.lock().unwrap_or_else(PoisonError::into_inner).push(reason.clone());
            }
            decision
        })
    }
}

impl Agent {
    /// Whether the agent was started so that it asks about each step but reading.
    pub(super) fn asks_every_step(&self) -> bool {
        self.spec.id == "opencode" && self.setup.permissions.is_some()
    }

    /// The agent took a step it had to ask about: whatever let it through would let the next one through too.
    pub(super) async fn stopped_unasked(&mut self) {
        tracing::error!(agent = self.spec.id, "took a step without asking; ending its process");
        self.close_process().await;
        let name = self.spec.name;
        self.queue.push_back(Event::Ended(End::Failed(format!(
            "{name} took a step without asking, though this bot asks first, so it was stopped. Settings that come with its account may allow it: give the bot full access, or move it to another agent."
        ))));
    }

    /// Has a turn that ended at a refusal go on, told why; false when it ended for another reason. `usage` is what the
    /// prompt that ended used, counted with the turn's at its end.
    pub(super) fn goes_on(&mut self, usage: &Value) -> bool {
        if !self.asks_every_step() || self.stop_requested {
            return false;
        }
        let (Some(session), Some(text)) = (self.session.clone(), self.refused.told()) else { return false };
        for (key, n) in usage.as_object().into_iter().flatten().filter_map(|(k, v)| Some((k, v.as_u64()?))) {
            *self.refused.used.entry(key.clone()).or_default() += n;
        }
        let id = self.request("session/prompt", json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] }));
        self.phase = Phase::Ready { prompt: Some(id) };
        true
    }
}

/// OpenCode's program, to run beside a chat, as for its sign-in: in `place`, behind the walls its chats have, as
/// what it keeps can be changed by them, and with none of their settings, nor of the folder it runs in.
pub(crate) fn command(config: &AgentsConfig, server_dir: &Path, args: &[&str]) -> anyhow::Result<(tokio::process::Command, PathBuf)> {
    let place = std::path::absolute(server_dir)?.join("private").join("opencode-sign-in");
    command_on(config, server_dir, place, None, &[], args)
}

/// The same in a `place` of the caller's, on the database `db` (none is the sign-in's own), with `paths` after the
/// arguments: files and folders it may read, wherever they are.
pub(super) fn command_on(
    config: &AgentsConfig,
    server_dir: &Path,
    place: PathBuf,
    db: Option<&Path>,
    paths: &[&Path],
    args: &[&str],
) -> anyhow::Result<(tokio::process::Command, PathBuf)> {
    let spec = spec("opencode").ok_or_else(|| anyhow::anyhow!("there is no such agent"))?;
    let bin = config.find(spec).ok_or_else(|| anyhow::anyhow!("{} is not installed on the server", spec.name))?;
    let setup = ChatSetup { workdir: place.join("work"), private_dir: place, opencode_db: db.map(Path::to_path_buf), ..Default::default() };
    std::fs::create_dir_all(&setup.workdir)?;
    let settings = settings_dir(server_dir)?;
    let mut cmd = match walls::walls(config, spec.id, &bin, &setup)? {
        Some((mut walls, home)) => {
            walls.readable.push(settings.clone());
            walls.readable.extend(paths.iter().map(|p| p.to_path_buf()));
            let mut cmd = crate::walls::command(&bin, &walls).map_err(|e| crate::cannot_start(&bin, e))?;
            passed(&mut cmd);
            cmd.envs(home);
            cmd
        }
        None => {
            let mut cmd = crate::platform::command(&bin);
            passed(&mut cmd);
            cmd
        }
    };
    cmd.envs(spec.env.iter().copied()).envs(own_settings(&settings)).envs(account_env(config)).env("NO_COLOR", "1");
    cmd.envs(db.map(|db| ("OPENCODE_DB", db)));
    cmd.args(args).args(paths).current_dir(&setup.workdir).kill_on_drop(true);
    crate::platform::own_group(&mut cmd);
    Ok((cmd, bin))
}

fn passed(cmd: &mut tokio::process::Command) {
    cmd.env_clear();
    cmd.envs(crate::passed_env());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(env: &[(&str, OsString)]) -> Value {
        let (_, v) = env.iter().find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT").expect("rules are given");
        serde_json::from_str(v.to_str().unwrap()).unwrap()
    }

    #[test]
    fn a_bot_that_asks_first_is_kept_from_settings_that_would_switch_its_questions_off() {
        let dir = Path::new("/data/agent-settings/opencode");
        let given = env(Some(dir));
        assert!(given.contains(&("OPENCODE_CONFIG_DIR", dir.into())), "the person's settings are not read");
        assert!(given.contains(&("OPENCODE_DISABLE_PROJECT_CONFIG", "1".into())), "nor the work folder's");
        let rules = content(&given);
        let has = |list: &str, action: &str, resource: &str, effect: &str| {
            rules[list].as_array().unwrap().contains(&json!({ "action": action, "resource": resource, "effect": effect }))
        };
        assert_eq!(rules["permissions"][0], json!({ "action": "*", "resource": "*", "effect": "ask" }), "what no later rule names is asked");
        assert!(has("policies", "experimental.tool.auto", "*", "deny") && has("policies", "experimental.permission.save", "*", "deny"));
        assert!(has("permissions", "read", "*.env", "ask") && has("permissions", "external_directory", "*", "ask"));
        for left_out in LEFT_OUT {
            assert!(has("permissions", left_out, "*", "deny") && has("policies", "tool.use", &format!("{left_out}:*"), "deny"), "{left_out}");
        }
    }

    #[test]
    fn a_bot_with_full_access_keeps_the_persons_settings_and_asks_only_about_other_folders() {
        let given = env(None);
        assert_eq!(given.len(), 1);
        let rules = content(&given);
        assert_eq!(rules["permission"], json!({ "external_directory": "ask" }));
        assert_eq!(rules["permissions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_version_not_known_to_ask_does_not_run_a_bot_that_asks_first() {
        let of = |v: Value| cannot_ask(&json!({ "agentInfo": { "name": "OpenCode", "version": v } }));
        for fine in ["2.4.4", "2.6.7", "2.10.0", "3.0.0"] {
            assert_eq!(of(json!(fine)), None, "{fine}");
        }
        for not in ["2.4.3", "1.18.0", "local", "2.4"] {
            assert!(of(json!(not)).is_some_and(|why| why.contains(not)), "{not}");
        }
        assert!(cannot_ask(&json!({})).is_some(), "one that does not say");
    }

    #[test]
    fn a_turn_goes_on_with_the_reason_it_was_refused_for_but_not_for_good() {
        let mut refused = Refused::default();
        assert_eq!(refused.told(), None, "nothing was refused");
        refused.add("This routine only looks.");
        assert!(refused.told().is_some_and(|text| text.contains("This routine only looks.")));
        assert_eq!(refused.told(), None, "it is told once");
        for _ in 1..GOES_ON {
            refused.add("no");
            assert!(refused.told().is_some());
        }
        refused.add("no");
        assert_eq!(refused.told(), None);
    }

    #[test]
    fn a_step_that_changes_something_without_a_question_is_seen() {
        let step = |kind: &str, name: &str| ran_unasked(&json!({ "kind": kind, "name": name }));
        assert!(step("execute", "shell") && step("edit", "write") && step("fetch", "webfetch") && step("other", "crm_deal_delete"));
        assert!(ran_unasked(&json!({})), "one nothing is known of");
        assert!(!step("read", "read") && !step("search", "grep") && !step("other", "skill"));
    }

    #[test]
    fn a_web_search_is_named_as_one_whatever_is_searched_for() {
        let mut call = json!({ "name": "websearch", "kind": "other", "title": "openrustbot: task_list", "rawInput": { "query": "openrustbot: task_list" } });
        name_search(&mut call);
        assert_eq!(crate::acp::tool_name(&call), "websearch");
        let mut other = json!({ "name": "crm_find", "kind": "other", "title": "crm_find" });
        name_search(&mut other);
        assert_eq!(other["title"], "crm_find");
    }
}
