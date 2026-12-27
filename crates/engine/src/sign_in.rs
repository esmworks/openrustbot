//! Signs the server's agent CLIs in to the person's own subscriptions: Claude Code to Claude, Codex to ChatGPT,
//! Antigravity to Google and OpenCode to an OpenCode account. The server may have no browser and the person may be on another device, so each sign-in
//! is one the vendor's CLI offers for that: Codex and OpenCode give a device code to enter on the vendor's page; Claude Code and
//! Antigravity print a link and read back the code the page shows after signing in.
//!
//! The CLI does the sign-in and keeps the login where it always does, and it renews the token itself; the server
//! never reads, copies or logs the login, the link or the code. Signing out asks the CLI where it can, and otherwise
//! removes the login file the CLI is known to keep. It only shows the link (when it is on the vendor's
//! own host) and passes the pasted code to the CLI's standard input.

mod opencode;

use crate::claude::ClaudeConfig;
pub use opencode::{opencode, opencode_sign_out, opencode_signed_in};
pub(crate) use opencode::run as opencode_run;
use crate::PASSED_ENV;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, watch};

/// How long a CLI has to show its link or code.
const PROMPT_WAIT: Duration = Duration::from_secs(30);
/// How long the person has to finish on the vendor's page; a device code lasts about as long.
const PERSON_WAIT: Duration = Duration::from_secs(15 * 60);
/// How long a CLI has to finish once it has the code.
const FINISH_WAIT: Duration = Duration::from_secs(90);
/// What is kept of a CLI's output while looking for its link.
const MAX_OUTPUT: usize = 64 * 1024;
/// How long what a CLI wrote just before it ended is waited for, when a process it started keeps its output open.
const LAST_WORDS_WAIT: Duration = Duration::from_secs(2);

/// What the person is shown to go on.
#[derive(Debug, Clone, PartialEq)]
pub enum Prompt {
    /// Enter `code` on the page at `url`. Nothing is pasted back.
    Code { url: String, code: String },
    /// Sign in on the page at `url` and paste back the code it shows.
    Paste { url: String },
}

/// Where a sign-in is.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// The person is on the vendor's page.
    Waiting,
    /// The code went to the CLI, which is finishing.
    Checking,
    Done,
    Failed(String),
}

/// A sign-in under way. Dropping it ends the CLI.
pub struct SignIn {
    pub prompt: Prompt,
    codes: Option<mpsc::Sender<String>>,
    state: watch::Receiver<State>,
    task: tokio::task::JoinHandle<()>,
}

impl SignIn {
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    /// Passes the code the page showed to the CLI. Refused when this sign-in takes none or already has one.
    pub fn submit(&self, code: &str) -> anyhow::Result<()> {
        let code = pasted_code(code)?;
        let codes = self.codes.as_ref().ok_or_else(|| anyhow::anyhow!("this sign-in takes no code"))?;
        anyhow::ensure!(*self.state.borrow() == State::Waiting, "this sign-in is not waiting for a code");
        codes.try_send(code).map_err(|_| anyhow::anyhow!("this sign-in already has a code"))
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        // The task owns the CLI, which is started with `kill_on_drop`.
        self.task.abort();
    }
}

/// A code as pasted: trimmed, of a sane length, one line. Some pages show a whole address to paste, so it may hold
/// any printable characters.
fn pasted_code(code: &str) -> anyhow::Result<String> {
    let code = code.trim();
    anyhow::ensure!(!code.is_empty() && code.len() <= 4096 && !code.chars().any(char::is_control), "that is not a sign-in code");
    Ok(code.to_owned())
}

fn command(bin: &Path) -> Command {
    let mut cmd = crate::platform::command(bin);
    cmd.env_clear();
    for name in PASSED_ENV {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    cmd
}

// ----- Claude Code -----

const CLAUDE_HOSTS: &[&str] = &["claude.ai", "claude.com", "anthropic.com"];

/// `claude auth login --claudeai`, with the config folder the engine runs Claude Code with, so the login lands where
/// bots find it. It prints a link and asks for the code; nothing opens a browser on the server.
pub async fn claude(config: &ClaudeConfig) -> anyhow::Result<SignIn> {
    let mut cmd = command(&config.bin);
    claude_env(&mut cmd, config)?;
    cmd.args(["auth", "login", "--claudeai"]).env("BROWSER", "true").env("NO_COLOR", "1");
    let owned = config.clone();
    paste(cmd, &config.bin, CLAUDE_HOSTS, move || async move { claude_signed_in(&owned).await }).await
}

fn claude_env(cmd: &mut Command, config: &ClaudeConfig) -> anyhow::Result<()> {
    cmd.env("DISABLE_AUTOUPDATER", "1");
    crate::claude::home::folders(cmd, config)
}

/// Whether Claude Code says it is signed in (`claude auth status --json`).
pub async fn claude_signed_in(config: &ClaudeConfig) -> anyhow::Result<bool> {
    let bin = config.bin.as_path();
    let mut cmd = command(bin);
    claude_env(&mut cmd, config)?;
    cmd.args(["auth", "status", "--json"]).stdin(Stdio::null()).env("NO_COLOR", "1");
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("Claude Code did not answer"))?
        .map_err(|e| crate::cannot_start(bin, e))?;
    let status: Value = serde_json::from_slice(&out.stdout).map_err(|_| anyhow::anyhow!("Claude Code gave no status"))?;
    Ok(status.get("loggedIn").and_then(Value::as_bool) == Some(true))
}

/// `claude auth logout`, in the config folder the bots run Claude Code with, so the login they share ends; the CLI
/// knows where it keeps it (a file or the system keychain).
pub async fn claude_sign_out(config: &ClaudeConfig) -> anyhow::Result<()> {
    let bin = config.bin.as_path();
    let mut cmd = command(bin);
    claude_env(&mut cmd, config)?;
    cmd.args(["auth", "logout"]).stdin(Stdio::null()).env("NO_COLOR", "1");
    run_to_end(cmd, bin, "Claude Code").await
}

/// Runs a CLI command that takes no input, and fails with what it said when it does not succeed.
async fn run_to_end(mut cmd: Command, bin: &Path, name: &str) -> anyhow::Result<()> {
    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("{name} did not answer"))?
        .map_err(|e| crate::cannot_start(bin, e))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).trim().to_owned();
    let said: String = said.chars().take(500).collect();
    anyhow::bail!("{name} did not sign out{}", if said.is_empty() { String::new() } else { format!(": {said}") })
}

/// Removes a login kept in a file; one that is not there is already gone.
fn remove_login(file: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(anyhow::anyhow!("the login could not be removed: {e}")),
    }
}

// ----- Antigravity -----

const GOOGLE_HOSTS: &[&str] = &["accounts.google.com"];

/// The environment every Antigravity process gets, the agent's as well as its sign-in, so both use the same login:
/// in a file in its folder rather than a system keychain that one process may reach and another not, and no update
/// under a turn.
pub const ANTIGRAVITY_ENV: &[(&str, &str)] =
    &[("WSL_DISTRO_NAME", "openrustbot"), ("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1"), ("AGY_CLI_DISABLE_AUTO_UPDATE", "true")];

/// Antigravity's folders, given as flags because it ignores `GEMINI_HOME`; `--gemini-dir` must be absolute.
pub fn antigravity_args(home: &Path) -> Vec<String> {
    vec!["acp".into(), format!("--gemini-dir={}", gemini_dir(home).display()), "--app-data-dir=antigravity-acp".into()]
}

fn gemini_dir(home: &Path) -> PathBuf {
    home.join(".gemini")
}

/// Where Antigravity keeps its login once signed in.
pub fn antigravity_login(home: &Path) -> PathBuf {
    gemini_dir(home).join("antigravity-acp").join("antigravity-oauth-token")
}

/// Ends Antigravity's login by removing its file (see [`ANTIGRAVITY_ENV`]). Its own `logout` takes none of the folder
/// flags the bots run it with, so it would end some other login instead.
pub fn antigravity_sign_out(home: &Path) -> anyhow::Result<()> {
    remove_login(&antigravity_login(home))
}

/// `antigravity acp --login`. Told it runs over SSH, it prints the link rather than opening a browser, and reads the
/// code back.
pub async fn antigravity(bin: &Path, home: &Path) -> anyhow::Result<SignIn> {
    let mut cmd = command(bin);
    cmd.envs(ANTIGRAVITY_ENV.iter().copied()).env("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 0");
    cmd.args(antigravity_args(home)).arg("--login");
    let login = antigravity_login(home);
    paste(cmd, bin, GOOGLE_HOSTS, move || async move { Ok(login.is_file()) }).await
}

/// Starts a CLI that prints a sign-in link on one of `hosts` and asks for the code, and waits for the link.
async fn paste<F, Fut>(mut cmd: Command, bin: &Path, hosts: &'static [&'static str], confirm: F) -> anyhow::Result<SignIn>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = anyhow::Result<bool>> + Send,
{
    let mut child = cmd.spawn().map_err(|e| crate::cannot_start(bin, e))?;
    let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        anyhow::bail!("the sign-in process has no piped input or output");
    };
    let (out_tx, mut out) = mpsc::channel::<String>(64);
    forward(stdout, out_tx.clone());
    forward(stderr, out_tx.clone());
    drop(out_tx);
    let mut text = String::new();
    let url = tokio::time::timeout(PROMPT_WAIT, async {
        while let Some(chunk) = out.recv().await {
            if text.len() < MAX_OUTPUT {
                text.push_str(&chunk);
            }
            if let Some(url) = paste_prompt(&text, hosts) {
                return Some(url);
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| anyhow::anyhow!("the sign-in showed no link"))?;
    let (codes, code_rx) = mpsc::channel(1);
    let (state_tx, state) = watch::channel(State::Waiting);
    let task = tokio::spawn(async move {
        let end = finish_paste(child, stdin, out, code_rx, &state_tx, confirm).await;
        let _ = state_tx.send(match end {
            Ok(()) => State::Done,
            Err(e) => State::Failed(format!("{e:#}")),
        });
    });
    Ok(SignIn { prompt: Prompt::Paste { url }, codes: Some(codes), state, task })
}

/// Sends what a CLI writes to `tx` as it comes: a prompt that ends without a new line is not held back.
fn forward(mut pipe: impl tokio::io::AsyncRead + Unpin + Send + 'static, tx: mpsc::Sender<String>) {
    tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        loop {
            let n = match pipe.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let Some(read) = buf.get(..n) else { break };
            if tx.send(String::from_utf8_lossy(read).into_owned()).await.is_err() {
                break;
            }
        }
    });
}

async fn finish_paste<F, Fut>(
    mut child: Child,
    mut stdin: ChildStdin,
    mut out: mpsc::Receiver<String>,
    mut codes: mpsc::Receiver<String>,
    state: &watch::Sender<State>,
    confirm: F,
) -> anyhow::Result<()>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<bool>>,
{
    // The output is still read, so a full pipe does not stop the CLI; only its last line is kept, for an error.
    let (mut last, mut open) = (String::new(), true);
    let deadline = tokio::time::sleep(PERSON_WAIT);
    tokio::pin!(deadline);
    let code = loop {
        tokio::select! {
            code = codes.recv() => break code.ok_or_else(|| anyhow::anyhow!("the sign-in was closed"))?,
            chunk = out.recv(), if open => match chunk {
                Some(c) => keep_last_line(&mut last, &c),
                None => open = false,
            },
            exit = child.wait() => anyhow::bail!("the CLI ended before the code came ({})", exit?),
            _ = &mut deadline => anyhow::bail!("the sign-in took too long; start it again"),
        }
    };
    let _ = state.send(State::Checking);
    stdin.write_all(format!("{code}\n").as_bytes()).await?;
    stdin.flush().await?;
    let finish = async {
        loop {
            tokio::select! {
                chunk = out.recv(), if open => match chunk {
                    Some(c) => keep_last_line(&mut last, &c),
                    None => open = false,
                },
                exit = child.wait() => break exit,
            }
        }
    };
    let exit = tokio::time::timeout(FINISH_WAIT, finish).await.map_err(|_| anyhow::anyhow!("the code was not accepted"))??;
    // The exit can be seen before `forward` has passed on the last words the CLI wrote, which say why it refused the
    // code: they are read to the end of the output first.
    if open {
        let rest = async {
            while let Some(c) = out.recv().await {
                keep_last_line(&mut last, &c);
            }
        };
        let _ = tokio::time::timeout(LAST_WORDS_WAIT, rest).await;
    }
    if !exit.success() {
        // The CLI's last words say why, unless they repeat the code.
        let why = last.trim();
        if why.is_empty() || why.contains(&code) {
            anyhow::bail!("the code was not accepted");
        }
        anyhow::bail!("the code was not accepted: {}", why.chars().take(200).collect::<String>());
    }
    anyhow::ensure!(confirm().await?, "the CLI finished but is not signed in");
    Ok(())
}

fn keep_last_line(last: &mut String, chunk: &str) {
    let text = strip_escapes(chunk);
    if let Some(line) = text.lines().rev().find(|l| !l.trim().is_empty()) {
        *last = line.to_owned();
    }
}

/// The sign-in link once the CLI has also asked for the code: the first `https` address on one of `hosts`.
fn paste_prompt(output: &str, hosts: &[&str]) -> Option<String> {
    let text = strip_escapes(output);
    if !text.to_lowercase().contains("paste") {
        return None;
    }
    text.split_whitespace().map(|w| w.trim_end_matches([')', ',', '.', ';', '"', '\''])).find(|w| on_host(w, hosts)).map(str::to_owned)
}

/// Whether `url` is an `https` address on one of `hosts` or under it, with no user name in it.
fn on_host(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("").to_ascii_lowercase();
    hosts.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

/// The text without terminal escapes (colours, cursor moves).
fn strip_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            if c == '\r' {
                out.push('\n');
            } else if !c.is_control() || c == '\n' || c == '\t' {
                out.push(c);
            }
            continue;
        }
        match chars.next() {
            // A control sequence ends at its first letter-like byte.
            Some('[') => {
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            // An operating-system command ends at a bell or a string terminator.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' || (c == '\u{1b}' && chars.peek() == Some(&'\\')) {
                        chars.next_if_eq(&'\\');
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

// ----- Codex -----

const OPENAI_HOSTS: &[&str] = &["openai.com", "chatgpt.com"];

/// Codex's device-code sign-in, over its app-server in the login home (`CODEX_HOME`), where every bot's Codex finds
/// the login: OpenAI's page takes the code and Codex hears back on its own.
pub async fn codex(bin: &Path, login_home: &Path) -> anyhow::Result<SignIn> {
    std::fs::create_dir_all(login_home)?;
    let mut cmd = command(bin);
    cmd.env("CODEX_HOME", login_home).arg("app-server").stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| crate::cannot_start(bin, e))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        anyhow::bail!("the Codex process has no piped input or output");
    };
    let mut lines = BufReader::new(stdout).lines();
    let started = tokio::time::timeout(PROMPT_WAIT, async {
        send(&mut stdin, json!({ "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "openrustbot", "version": env!("CARGO_PKG_VERSION") } } })).await?;
        answer(&mut lines, 1).await?;
        send(&mut stdin, json!({ "method": "initialized" })).await?;
        send(&mut stdin, json!({ "id": 2, "method": "account/login/start", "params": { "type": "chatgptDeviceCode" } })).await?;
        answer(&mut lines, 2).await
    })
    .await
    .map_err(|_| anyhow::anyhow!("Codex did not start the sign-in"))??;
    let (Some(url), Some(code), Some(login)) =
        (
            started.get("verificationUrl").and_then(Value::as_str),
            started.get("userCode").and_then(Value::as_str),
            started.get("loginId").and_then(Value::as_str).map(str::to_owned),
        )
    else {
        anyhow::bail!("Codex gave no device code");
    };
    anyhow::ensure!(on_host(url, OPENAI_HOSTS), "Codex gave a sign-in page that is not OpenAI's");
    let prompt = Prompt::Code { url: url.to_owned(), code: code.to_owned() };
    let (state_tx, state) = watch::channel(State::Waiting);
    let task = tokio::spawn(async move {
        let end = async {
            let done = tokio::time::timeout(PERSON_WAIT, completed(&mut lines, &login))
                .await
                .map_err(|_| anyhow::anyhow!("the code ran out; start the sign-in again"))??;
            if !done.get("success").and_then(Value::as_bool).unwrap_or(false) {
                // A ChatGPT account may have sign-in by device code turned off, which the CLI does not say.
                anyhow::bail!(
                    "{}. If it keeps failing, check that sign-in with a device code is allowed in ChatGPT's security settings.",
                    done.get("error").and_then(Value::as_str).unwrap_or("the sign-in was not completed").trim_end_matches('.')
                );
            }
            let _ = state_tx.send(State::Checking);
            send(&mut stdin, json!({ "id": 3, "method": "account/read", "params": { "refreshToken": false } })).await?;
            let read = tokio::time::timeout(PROMPT_WAIT, answer(&mut lines, 3)).await.map_err(|_| anyhow::anyhow!("Codex did not answer"))??;
            anyhow::ensure!(read.pointer("/account/type").and_then(Value::as_str) == Some("chatgpt"), "Codex is not signed in to a ChatGPT account");
            anyhow::Ok(())
        }
        .await;
        drop(child);
        let _ = state_tx.send(match end {
            Ok(()) => State::Done,
            Err(e) => State::Failed(format!("{e:#}")),
        });
    });
    Ok(SignIn { prompt, codes: None, state, task })
}

/// Where Codex keeps its login in a login home.
pub fn codex_login(login_home: &Path) -> PathBuf {
    login_home.join("auth.json")
}

/// `codex logout` in the login home, then the login file is made sure to be gone, since that file is what says
/// Codex is signed in: a Codex that cannot sign out (or says it was not signed in) still leaves no login behind.
pub async fn codex_sign_out(bin: &Path, login_home: &Path) -> anyhow::Result<()> {
    let mut cmd = command(bin);
    cmd.env("CODEX_HOME", login_home).arg("logout").stdin(Stdio::null());
    if let Err(e) = run_to_end(cmd, bin, "Codex").await {
        tracing::info!("Codex's own sign-out did not finish, removing its login file: {e:#}");
    }
    remove_login(&codex_login(login_home))
}

async fn send(stdin: &mut ChildStdin, mut message: Value) -> anyhow::Result<()> {
    let Some(fields) = message.as_object_mut() else {
        anyhow::bail!("a request to Codex must be a JSON object");
    };
    fields.insert("jsonrpc".to_owned(), json!("2.0"));
    stdin.write_all(format!("{message}\n").as_bytes()).await?;
    stdin.flush().await?;
    Ok(())
}

type Lines = tokio::io::Lines<BufReader<tokio::process::ChildStdout>>;

/// The result of request `id`, past the notifications before it.
async fn answer(lines: &mut Lines, id: u64) -> anyhow::Result<Value> {
    while let Some(line) = lines.next_line().await? {
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        if m.get("id").and_then(Value::as_u64) == Some(id) && m.get("method").is_none() {
            if let Some(e) = m.get("error") {
                anyhow::bail!("Codex refused: {}", e.get("message").and_then(Value::as_str).unwrap_or("no reason given"));
            }
            return Ok(m.get("result").cloned().unwrap_or_default());
        }
    }
    anyhow::bail!("Codex ended")
}

/// The completion of sign-in `login`.
async fn completed(lines: &mut Lines, login: &str) -> anyhow::Result<Value> {
    while let Some(line) = lines.next_line().await? {
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        if m.get("method").and_then(Value::as_str) == Some("account/login/completed") {
            let p = m.get("params").unwrap_or(&Value::Null);
            if p.get("loginId").and_then(Value::as_str).is_none_or(|id| id == login) {
                return Ok(p.clone());
            }
        }
    }
    anyhow::bail!("Codex ended before the sign-in finished")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_is_taken_only_on_the_vendors_host_once_the_code_is_asked_for() {
        let claude = "Opening browser to sign in…\nIf the browser didn't open, visit:\nhttps://claude.ai/oauth/authorize?code=true&x=1\n";
        assert_eq!(paste_prompt(claude, CLAUDE_HOSTS), None, "no code asked for yet");
        let asked = format!("{claude}Paste code here if prompted > ");
        assert_eq!(paste_prompt(&asked, CLAUDE_HOSTS).as_deref(), Some("https://claude.ai/oauth/authorize?code=true&x=1"));
        let google = "Open this link in a browser to log in with Google:\n\n  \u{1b}[4mhttps://accounts.google.com/o/oauth2/auth?a=b\u{1b}[0m\n\nThen paste the authorization code, or the full URL of the page you land on, and press Enter:";
        assert_eq!(paste_prompt(google, GOOGLE_HOSTS).as_deref(), Some("https://accounts.google.com/o/oauth2/auth?a=b"));
        for other in ["https://claude.ai.evil.com/x", "https://evil.com/?claude.ai", "https://u@claude.ai/x", "http://claude.ai/x"] {
            assert_eq!(paste_prompt(&format!("{other}\npaste the code"), CLAUDE_HOSTS), None, "{other}");
        }
        assert!(on_host("https://auth.openai.com/codex/device", OPENAI_HOSTS));
    }

    #[test]
    fn a_pasted_code_is_one_sane_line() {
        assert_eq!(pasted_code("  abc#def  \n").unwrap(), "abc#def");
        assert!(pasted_code("").is_err());
        assert!(pasted_code("a\nb").is_err());
        assert!(pasted_code(&"x".repeat(5000)).is_err());
    }

    #[tokio::test]
    async fn the_reason_a_cli_gives_is_kept_when_its_exit_is_seen_first() {
        // The CLI reads the code and ends at once; what it wrote comes through only after its exit is seen.
        let mut child = Command::new("sh")
            .args(["-c", "read code; exit 1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let (out_tx, out) = mpsc::channel(8);
        let (code_tx, codes) = mpsc::channel(1);
        let (state, _seen) = watch::channel(State::Waiting);
        code_tx.send("wrong".into()).await.unwrap();
        let late = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            out_tx.send("OAuth error: Invalid code\n".to_owned()).await.unwrap();
        });
        let err = finish_paste(child, stdin, out, codes, &state, || async { Ok(false) }).await.unwrap_err();
        late.await.unwrap();
        assert_eq!(format!("{err:#}"), "the code was not accepted: OAuth error: Invalid code");
    }

    #[test]
    fn terminal_escapes_are_left_out() {
        assert_eq!(strip_escapes("\u{1b}[1;32mok\u{1b}[0m\r\n\u{1b}]8;;https://x\u{1b}\\link\u{1b}]8;;\u{7}"), "ok\n\nlink");
    }
}
