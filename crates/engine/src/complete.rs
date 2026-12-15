//! One question to Claude and its one answer, with no tools, no session kept and none of the person's settings: for
//! a small job beside a chat (a second look at a step), not a conversation.

use crate::claude::ClaudeConfig;
use crate::{ModelUsage, PASSED_ENV, Usage};
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// What Claude answered, and what that cost.
#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    pub text: String,
    pub usage: Usage,
}

/// Asks `model` once. `system` goes on the command line, so it must hold nothing private; `user` goes on stdin. Runs
/// in `scratch`, an empty folder, so no project's files or settings reach the model. Ends the process when `wait`
/// passes or when the returned future is dropped.
pub async fn claude(config: &ClaudeConfig, scratch: &Path, model: &str, system: &str, user: &str, wait: Duration) -> anyhow::Result<Completion> {
    std::fs::create_dir_all(scratch)?;
    let mut cmd = crate::platform::command(config.bin.as_ref());
    cmd.env_clear();
    for key in PASSED_ENV {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.env("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", if config.scrub_env { "1" } else { "0" });
    cmd.env("DISABLE_AUTOUPDATER", "1");
    if let Some(dir) = &config.config_dir {
        cmd.env("CLAUDE_CONFIG_DIR", dir);
    }
    cmd.args([
        "-p",
        "--model",
        model,
        "--output-format",
        "json",
        "--tools",
        "",
        "--no-session-persistence",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--system-prompt",
        system,
    ])
    .current_dir(scratch)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    crate::platform::own_group(&mut cmd);
    let mut child = crate::start(&mut cmd, &config.bin)?;
    let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("the Claude process has no piped stdin"))?;
    let ask = async {
        stdin.write_all(user.as_bytes()).await?;
        drop(stdin);
        child.wait_with_output().await
    };
    let out = tokio::time::timeout(wait, ask).await.map_err(|_| anyhow::anyhow!("Claude did not answer in time"))??;
    let text = String::from_utf8_lossy(&out.stdout);
    parse(&text).ok_or_else(|| {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::anyhow!("Claude gave no answer: {}", err.lines().last().or(text.lines().last()).unwrap_or(""))
    })
}

/// The answer and its cost from the CLI's `--output-format json` result; none when it is not a successful result.
pub fn parse(output: &str) -> Option<Completion> {
    let v: Value = serde_json::from_str(output.trim()).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("result") || v.get("is_error").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let text = v.get("result")?.as_str()?.to_owned();
    let models = v
        .get("modelUsage")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(model, t)| {
            let n = |k: &str| t.get(k).and_then(Value::as_u64).unwrap_or(0);
            ModelUsage {
                model: model.clone(),
                input_tokens: n("inputTokens"),
                output_tokens: n("outputTokens"),
                cache_read_tokens: n("cacheReadInputTokens"),
                cache_write_tokens: n("cacheCreationInputTokens"),
                cost_usd: t.get("costUSD").and_then(Value::as_f64),
            }
        })
        .filter(|m| !m.is_empty())
        .collect();
    Some(Completion { text, usage: Usage { models } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_answer_and_its_cost_from_a_result() {
        // Cut from a real `claude -p --output-format json` answer.
        let out = r#"{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.0002318,
            "modelUsage":{"claude-haiku-5-5":{"inputTokens":2,"outputTokens":62,"cacheReadInputTokens":0,
            "cacheCreationInputTokens":1003,"costUSD":0.0002318}},
            "result":"{\"concern\": true, \"note\": \"This deletes the whole home folder.\"}"}"#;
        let c = parse(out).unwrap();
        assert_eq!(c.text, r#"{"concern": true, "note": "This deletes the whole home folder."}"#);
        assert_eq!(c.usage.models.len(), 1);
        let m = &c.usage.models[0];
        assert_eq!((m.model.as_str(), m.input_tokens, m.output_tokens, m.cache_write_tokens), ("claude-haiku-5-5", 2, 62, 1003));
        assert_eq!(m.cost_usd, Some(0.0002318));
    }

    #[test]
    fn an_error_or_other_output_is_no_answer() {
        assert_eq!(parse(r#"{"type":"result","is_error":true,"result":"Not logged in"}"#), None);
        assert_eq!(parse("Error: something"), None);
    }
}
