//! OpenCode to an OpenCode account: its CLI shows a device code to enter on opencode.ai, waits for it, and ends once
//! the account is kept. OpenCode keeps its accounts in a database of its own, so whether it is signed in is asked of
//! the CLI, not read from a file.
//!
//! Each command runs with a server of its own (`--standalone`): without that the CLI would leave a background service
//! running, and use one that a person or a bot started.

use super::{LAST_WORDS_WAIT, PERSON_WAIT, PROMPT_WAIT, Prompt, SignIn, State, forward, keep_last_line, on_host, strip_escapes};
use crate::agents::{AgentsConfig, opencode::command};
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Child;
use tokio::sync::{mpsc, watch};

/// OpenCode's name for its own account among the services it can sign in to.
const ACCOUNT: &str = "opencode";
const HOSTS: &[&str] = &["opencode.ai"];
/// How long a command that only looks or signs out has.
const ANSWER_WAIT: Duration = Duration::from_secs(30);

/// The CLI with the server it started, which are ended together: the server would go on without it.
pub(crate) struct Led(pub(crate) Child);

impl Drop for Led {
    fn drop(&mut self) {
        // Its id is gone once it has ended and was waited for.
        if let Some(pid) = self.0.id() {
            crate::platform::end_group(pid);
        }
    }
}

/// Starts a sign-in to an OpenCode account and waits for its code. `server_dir` is the server's data folder.
pub async fn opencode(config: &AgentsConfig, server_dir: &Path) -> anyhow::Result<SignIn> {
    let (mut cmd, bin) = command(config, server_dir, &["auth", "login", ACCOUNT, "--method", "device", "--standalone"])?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| crate::cannot_start(&bin, e))?;
    let (tx, mut out) = mpsc::channel(64);
    if let Some(pipe) = child.stdout.take() {
        forward(pipe, tx.clone());
    }
    if let Some(pipe) = child.stderr.take() {
        forward(pipe, tx);
    }
    let mut led = Led(child);
    let (mut said, mut last) = (String::new(), String::new());
    let shown = async {
        while let Some(chunk) = out.recv().await {
            keep_last_line(&mut last, &chunk);
            // The spinner writes without end; what matters comes in the first lines.
            if said.len() < super::MAX_OUTPUT {
                said.push_str(&chunk);
            }
            if let Some(prompt) = device_prompt(&said) {
                return Some(prompt);
            }
        }
        None
    };
    let prompt = tokio::time::timeout(PROMPT_WAIT, shown).await.map_err(|_| anyhow::anyhow!("OpenCode showed no code"))?;
    let Some(prompt) = prompt else {
        anyhow::bail!("OpenCode did not start the sign-in{}", why(&last));
    };
    let (config, server_dir) = (config.clone(), server_dir.to_owned());
    let (state_tx, state) = watch::channel(State::Waiting);
    let task = tokio::spawn(async move {
        let end = async {
            let waited = async {
                // Read all along, so a full pipe does not stop the CLI.
                while let Some(chunk) = out.recv().await {
                    keep_last_line(&mut last, &chunk);
                }
                led.0.wait().await
            };
            let exit = tokio::time::timeout(PERSON_WAIT, waited).await.map_err(|_| anyhow::anyhow!("the code ran out; start the sign-in again"))??;
            anyhow::ensure!(exit.success(), "the sign-in was not completed{}", why(&last));
            let _ = state_tx.send(State::Checking);
            anyhow::ensure!(opencode_signed_in(&config, &server_dir).await?, "OpenCode finished but is not signed in");
            anyhow::Ok(())
        }
        .await;
        drop(led);
        let _ = state_tx.send(match end {
            Ok(()) => State::Done,
            Err(e) => State::Failed(format!("{e:#}")),
        });
    });
    Ok(SignIn { prompt, codes: None, state, task })
}

/// The CLI's last words, to follow what went wrong.
fn why(last: &str) -> String {
    let last: String = last.trim_matches(|c: char| !c.is_alphanumeric()).chars().take(200).collect();
    if last.is_empty() { last } else { format!(": {last}") }
}

/// The page and the code, once the CLI has written both on whole lines.
fn device_prompt(output: &str) -> Option<Prompt> {
    let text = strip_escapes(output);
    let (whole, _) = text.rsplit_once('\n')?;
    let code = whole.lines().find_map(|l| l.split_once("Enter code:")).map(|(_, code)| code.trim())?;
    let sane = !code.is_empty() && code.len() <= 32 && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let url = whole.split_whitespace().find(|w| on_host(w, HOSTS))?;
    sane.then(|| Prompt::Code { url: url.to_owned(), code: code.to_owned() })
}

/// Whether OpenCode holds an account of its own that works.
pub async fn opencode_signed_in(config: &AgentsConfig, server_dir: &Path) -> anyhow::Result<bool> {
    Ok(accounts(&listed(config, server_dir).await?).any(|c| c.pointer("/status/status").and_then(Value::as_str) != Some("needs_auth")))
}

/// Signs OpenCode out of every account of its own. The keys of other providers it keeps are the person's and stay.
pub async fn opencode_sign_out(config: &AgentsConfig, server_dir: &Path) -> anyhow::Result<()> {
    let list = listed(config, server_dir).await?;
    for id in accounts(&list).filter_map(|c| c.get("id")?.as_str()) {
        run(config, server_dir, &["auth", "logout", ACCOUNT, id, "--standalone"]).await?;
    }
    Ok(())
}

async fn listed(config: &AgentsConfig, server_dir: &Path) -> anyhow::Result<Value> {
    let out = run(config, server_dir, &["auth", "list", "--format", "json", "--standalone"]).await?;
    serde_json::from_str(&out).map_err(|_| anyhow::anyhow!("OpenCode's list of accounts does not read"))
}

/// The accounts of OpenCode's own in its list: those it keeps, not a key in the environment.
fn accounts(list: &Value) -> impl Iterator<Item = &Value> {
    let of = |i: &&Value| i.get("id").and_then(Value::as_str) == Some(ACCOUNT);
    let own = list.as_array().into_iter().flatten().find(of);
    let kept = |c: &&Value| c.get("type").and_then(Value::as_str) == Some("credential");
    own.and_then(|i| i.get("connections")?.as_array()).into_iter().flatten().filter(kept)
}

/// Runs a command to its end and gives what it wrote.
pub(crate) async fn run(config: &AgentsConfig, server_dir: &Path, args: &[&str]) -> anyhow::Result<String> {
    let (mut cmd, bin) = command(config, server_dir, args)?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| crate::cannot_start(&bin, e))?;
    let (out, err) = (read_all(child.stdout.take()), read_all(child.stderr.take()));
    let mut led = Led(child);
    let exit = tokio::time::timeout(ANSWER_WAIT, led.0.wait()).await.map_err(|_| anyhow::anyhow!("OpenCode did not answer"))??;
    // A process it started may keep its output open.
    let (out, err) = tokio::time::timeout(LAST_WORDS_WAIT, async { (out.await, err.await) }).await.map_err(|_| anyhow::anyhow!("OpenCode did not end its answer"))?;
    if !exit.success() {
        let mut last = String::new();
        keep_last_line(&mut last, if err.trim().is_empty() { &out } else { &err });
        anyhow::bail!("OpenCode did not answer{}", why(&last));
    }
    Ok(out)
}

/// Reads a pipe to its end on a task of its own, so neither pipe fills up while the other is read.
fn read_all(pipe: Option<impl tokio::io::AsyncRead + Unpin + Send + 'static>) -> impl std::future::Future<Output = String> {
    let (tx, mut rx) = mpsc::channel(64);
    if let Some(pipe) = pipe {
        forward(pipe, tx);
    }
    let task = tokio::spawn(async move {
        let mut text = String::new();
        while let Some(chunk) = rx.recv().await {
            if text.len() < super::MAX_OUTPUT {
                text.push_str(&chunk);
            }
        }
        text
    });
    async move { task.await.unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_code_and_its_page_are_read_from_what_the_cli_draws() {
        let start = "\u{1b}[90m┌\u{1b}[39m  Connect an integration\n\u{1b}[?25l│\n◒  Starting authorization\u{1b}[999D\u{1b}[J◇  Authorization started\n\u{1b}[?25h│\n●  Enter code: BCDF-GHJK\n│\n";
        assert_eq!(device_prompt(start), None, "the page is not there yet");
        let half = format!("{start}●  https://opencode.ai/console/dev");
        assert_eq!(device_prompt(&half), None, "a line still being written");
        let whole = format!("{start}●  https://opencode.ai/console/device?user_code=BCDF-GHJK&client_id=opencode-cli\n│\n");
        let page = "https://opencode.ai/console/device?user_code=BCDF-GHJK&client_id=opencode-cli";
        assert_eq!(device_prompt(&whole), Some(Prompt::Code { url: page.into(), code: "BCDF-GHJK".into() }));
        assert_eq!(device_prompt(&whole.replace("https://opencode.ai", "https://opencode.ai.example.com")), None, "another host's page");
    }

    #[test]
    fn only_an_account_of_opencodes_own_that_works_counts() {
        let list = |status: Value| {
            json!([
                { "id": "openai", "connections": [{ "type": "credential", "id": "cred_1" }] },
                { "id": "opencode", "connections": [{ "type": "env", "name": "OPENCODE_API_KEY" }, { "type": "credential", "id": "cred_2", "status": status }] },
            ])
        };
        let ids = |v: &Value| accounts(v).filter_map(|c| c["id"].as_str().map(str::to_owned)).collect::<Vec<_>>();
        assert_eq!(ids(&list(Value::Null)), ["cred_2"]);
        assert!(ids(&json!([])).is_empty() && ids(&json!({ "error": "x" })).is_empty());
    }
}
