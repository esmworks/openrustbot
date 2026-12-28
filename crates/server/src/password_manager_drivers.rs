//! The password managers' own command-line programs, run for the vault (`password_managers`): Bitwarden's `bw` and
//! Proton Pass's `pass-cli`. Each manager's sign-in state lives in a folder of its own under the data folder, apart
//! from any the machine's user has signed in.
//!
//! Secrets go to a program as environment variables, never as arguments: arguments are seen by anyone on the machine
//! who lists processes. A program gets only those variables, its state folder and the search path, so the server's
//! own secrets stay out of it. What a program writes to stderr is logged, never handed to a bot.

use protocol::{PasswordManagerKind, PasswordManagerProblem};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

const RUN_FOR: Duration = Duration::from_secs(60);
const OUTPUT_MAX: usize = 32 * 1024 * 1024;
/// How long the values a Bitwarden list carried are used before a login is read on its own.
const RECENT: Duration = Duration::from_secs(30);

/// A login a manager holds, as listed: where it may be typed, never its password.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What the manager finds it by again: its own ids only.
    pub reference: String,
    /// The addresses it is for; `true` when the manager fills it on that host alone, not its subdomains.
    pub urls: Vec<(String, bool)>,
}

/// A login's values, read from the manager only when a page asks for one.
#[derive(Clone, PartialEq)]
pub struct Login {
    pub username: String,
    pub password: String,
    /// The authenticator setup as the manager keeps it: a secret or an otpauth link.
    pub totp: Option<String>,
}

/// Why a manager could not be read. `detail` is for the log only.
#[derive(Debug)]
pub struct Failed {
    pub problem: PasswordManagerProblem,
    pub detail: String,
}

/// A manager of a kind this server cannot read: one kept by a newer server, read after going back to this one.
fn unknown_kind() -> Failed {
    failed(PasswordManagerProblem::Failed, "a kind of manager this server does not know")
}

fn failed(problem: PasswordManagerProblem, detail: impl Into<String>) -> Failed {
    Failed { problem, detail: detail.into() }
}

/// What a manager is connected with; sealed in the database, opened only to run its program.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub enum Secret {
    Token(String),
    Bitwarden { client_id: String, client_secret: String, password: String },
}

pub struct Setup {
    pub kind: PasswordManagerKind,
    pub secret: Secret,
    /// The folder or vault to read; empty for all a Proton Pass token sees.
    pub scope: String,
    pub server: Option<String>,
    pub state_dir: PathBuf,
    pub program: PathBuf,
}

struct Ran {
    ok: bool,
    stdout: String,
    stderr: String,
}

/// The server's proxy and certificate settings, passed on: behind a proxy or a company's certificate the manager
/// could reach its server no other way. They hold no secret of the person's.
const NETWORK_ENV: &[&str] = &[
    "HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy", "SSL_CERT_FILE",
    "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE",
];

/// Runs a manager's program with only the variables given, the search path and the network settings.
async fn run(program: &PathBuf, args: &[&str], env: &[(&str, &str)]) -> Result<Ran, Failed> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args).env_clear().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    for name in NETWORK_ENV {
        if let Some(value) = system_proxy::var(name) {
            cmd.env(name, value);
        }
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    let child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => failed(PasswordManagerProblem::NoCli, program.display().to_string()),
        _ => failed(PasswordManagerProblem::Failed, e.to_string()),
    })?;
    let out = tokio::time::timeout(RUN_FOR, child.wait_with_output())
        .await
        .map_err(|_| failed(PasswordManagerProblem::Failed, "the program did not answer in time"))?
        .map_err(|e| failed(PasswordManagerProblem::Failed, e.to_string()))?;
    if out.stdout.len() > OUTPUT_MAX {
        return Err(failed(PasswordManagerProblem::Failed, "the answer is too long"));
    }
    Ok(Ran { ok: out.status.success(), stdout: String::from_utf8_lossy(&out.stdout).into_owned(), stderr: String::from_utf8_lossy(&out.stderr).chars().take(300).collect() })
}

fn parse(text: &str) -> Result<Value, Failed> {
    serde_json::from_str(text).map_err(|_| failed(PasswordManagerProblem::Failed, "unreadable answer"))
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// A manager's own ids: letters, digits and the few marks they use; anything else is not passed on.
fn is_id(id: &str) -> bool {
    (1..=200).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'=' | b'-'))
}

/// The first array held under `key` anywhere in `v`, however deep: the JSON shape is read loosely.
fn find_array<'a>(v: &'a Value, key: &str, depth: u32) -> Option<&'a Vec<Value>> {
    if depth > 6 {
        return None;
    }
    match v {
        Value::Object(o) => o.get(key).and_then(Value::as_array).or_else(|| o.values().find_map(|c| find_array(c, key, depth + 1))),
        Value::Array(a) => a.iter().find_map(|c| find_array(c, key, depth + 1)),
        _ => None,
    }
}

#[derive(Default)]
struct State {
    /// Bitwarden's unlocked session.
    session: Option<String>,
    recent: HashMap<String, Login>,
    recent_until: Option<Instant>,
    /// The id of the Bitwarden folder bots may read, as the last list found it.
    folder: Option<String>,
    /// Whether Proton Pass was signed in by this server.
    signed_in: bool,
}

/// A connected manager's program. One command runs at a time: they share the state folder.
pub struct Driver {
    setup: Setup,
    state: tokio::sync::Mutex<State>,
}

impl Driver {
    pub fn new(setup: Setup) -> Self {
        Driver { setup, state: Default::default() }
    }

    /// Signs in when needed and lists the logins in the folder or vault bots may read.
    pub async fn entries(&self) -> Result<Vec<Entry>, Failed> {
        let mut st = self.state.lock().await;
        match self.setup.kind {
            PasswordManagerKind::Bitwarden => {
                // A session that ran out is opened again once.
                let mut again = true;
                loop {
                    let session = self.unlock(&mut st).await?;
                    match self.bw_list(&mut st, &session).await {
                        Err(e) if again && e.problem == PasswordManagerProblem::Failed => (st.session, again) = (None, false),
                        other => return other,
                    }
                }
            }
            PasswordManagerKind::ProtonPass => self.pass_list(&mut st).await,
            PasswordManagerKind::Unknown => Err(unknown_kind()),
        }
    }

    /// A login's values, read now.
    pub async fn login(&self, reference: &str) -> Result<Login, Failed> {
        let mut st = self.state.lock().await;
        match self.setup.kind {
            PasswordManagerKind::Bitwarden => {
                if !is_id(reference) {
                    return Err(failed(PasswordManagerProblem::Failed, "ref"));
                }
                if st.recent_until.is_some_and(|t| Instant::now() < t) {
                    // A list that left the password out is no answer: the item is read on its own.
                    if let Some(kept) = st.recent.get(reference).filter(|l| !l.password.is_empty()) {
                        return Ok(kept.clone());
                    }
                } else {
                    st.recent.clear();
                }
                if st.folder.is_none() {
                    let session = self.unlock(&mut st).await?;
                    self.bw_list(&mut st, &session).await?;
                }
                let mut again = true;
                loop {
                    let session = self.unlock(&mut st).await?;
                    match self.bw(&["get", "item", reference], &[("BW_SESSION", &session)]).await {
                        Err(e) if again && e.problem == PasswordManagerProblem::Failed => (st.session, again) = (None, false),
                        Err(e) => return Err(e),
                        Ok(out) => {
                            let it = parse(&out)?;
                            if it.get("type").and_then(Value::as_i64) != Some(1) || it.get("reprompt").and_then(Value::as_i64) == Some(1) {
                                return Err(failed(PasswordManagerProblem::Failed, "not a login"));
                            }
                            // A login taken out of the folder or put in the trash since the list was read is the person
                            // taking it away from the bots: a kept list still naming it does not bring it back.
                            let in_folder = st.folder.as_deref().is_some_and(|f| text(it.get("folderId")) == f);
                            if !in_folder || it.get("deletedDate").is_some_and(|d| !d.is_null()) {
                                return Err(failed(PasswordManagerProblem::Failed, "no longer in the folder"));
                            }
                            return Ok(bw_login(&it));
                        }
                    }
                }
            }
            PasswordManagerKind::ProtonPass => {
                let (share, id) = reference.split_once('/').unwrap_or_default();
                if !is_id(share) || !is_id(id) {
                    return Err(failed(PasswordManagerProblem::Failed, "ref"));
                }
                let password = self.pass_field(&mut st, reference, "password").await?;
                if password.is_empty() {
                    return Err(failed(PasswordManagerProblem::Failed, "no password"));
                }
                let mut username = self.pass_field(&mut st, reference, "username").await?;
                if username.is_empty() {
                    username = self.pass_field(&mut st, reference, "email").await?;
                }
                let totp = Some(self.pass_field(&mut st, reference, "totp?totp=uri").await?).filter(|t| !t.is_empty());
                Ok(Login { username, password, totp })
            }
            PasswordManagerKind::Unknown => Err(unknown_kind()),
        }
    }

    // ---- Bitwarden ----------------------------------------------------------------------------------------------

    async fn bw(&self, args: &[&str], env: &[(&str, &str)]) -> Result<String, Failed> {
        let dir = self.setup.state_dir.to_string_lossy();
        let mut all_env = vec![("BITWARDENCLI_APPDATA_DIR", dir.as_ref()), ("HOME", dir.as_ref())];
        all_env.extend_from_slice(env);
        let mut all_args = args.to_vec();
        all_args.push("--nointeraction");
        let r = run(&self.setup.program, &all_args, &all_env).await?;
        if !r.ok {
            return Err(failed(PasswordManagerProblem::Failed, r.stderr.trim()));
        }
        Ok(r.stdout)
    }

    /// The unlocked session, signing in with the API key and unlocking with the master password when needed. A
    /// refusal at either step is the details no longer being taken.
    async fn unlock(&self, st: &mut State) -> Result<String, Failed> {
        if let Some(s) = &st.session {
            return Ok(s.clone());
        }
        let Secret::Bitwarden { client_id, client_secret, password } = &self.setup.secret else {
            return Err(failed(PasswordManagerProblem::Auth, "not a Bitwarden secret"));
        };
        let as_auth = |e: Failed| if e.problem == PasswordManagerProblem::Failed { failed(PasswordManagerProblem::Auth, e.detail) } else { e };
        let status = text(parse(&self.bw(&["status"], &[]).await?)?.get("status"));
        if status == "unauthenticated" {
            if let Some(server) = &self.setup.server {
                self.bw(&["config", "server", server], &[]).await?;
            }
            self.bw(&["login", "--apikey"], &[("BW_CLIENTID", client_id), ("BW_CLIENTSECRET", client_secret)]).await.map_err(as_auth)?;
        }
        let key = self.bw(&["unlock", "--passwordenv", "BW_PASSWORD", "--raw"], &[("BW_PASSWORD", password)]).await.map_err(as_auth)?.trim().to_owned();
        if key.is_empty() {
            return Err(failed(PasswordManagerProblem::Auth, "no session"));
        }
        st.session = Some(key.clone());
        Ok(key)
    }

    async fn bw_list(&self, st: &mut State, session: &str) -> Result<Vec<Entry>, Failed> {
        let env = [("BW_SESSION", session)];
        self.bw(&["sync"], &env).await?;
        let folders = parse(&self.bw(&["list", "folders"], &env).await?)?;
        let id = folders.as_array().into_iter().flatten().find(|f| text(f.get("name")) == self.setup.scope).map(|f| text(f.get("id"))).unwrap_or_default();
        if !is_id(&id) {
            st.folder = None;
            return Err(failed(PasswordManagerProblem::Scope, self.setup.scope.clone()));
        }
        st.folder = Some(id.clone());
        let items = parse(&self.bw(&["list", "items", "--folderid", &id], &env).await?)?;
        let logins: Vec<&Value> = items
            .as_array()
            .into_iter()
            .flatten()
            .filter(|it| it.get("type").and_then(Value::as_i64) == Some(1) && it.get("reprompt").and_then(Value::as_i64) != Some(1) && is_id(&text(it.get("id"))))
            .collect();
        // The list already carries the values: the logins a page asks for right after are taken from it, not read a
        // second time. Kept only briefly.
        st.recent = logins.iter().map(|it| (text(it.get("id")), bw_login(it))).collect();
        st.recent_until = Some(Instant::now() + RECENT);
        Ok(logins
            .iter()
            .map(|it| Entry {
                reference: text(it.get("id")),
                urls: it
                    .pointer("/login/uris")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    // The match setting: none or 0 the base domain, 1 the host, 2 an address that starts with it, 3 the
                    // exact address, 4 a regular expression, 5 never. A regular expression is not read and "never" is
                    // left out; 1 to 3 are filled on the address's host alone.
                    .filter_map(|u| {
                        let m = u.get("match").and_then(Value::as_i64);
                        let url = text(u.get("uri"));
                        (!matches!(m, Some(4 | 5)) && !url.is_empty()).then_some((url, matches!(m, Some(1..=3))))
                    })
                    .collect(),
            })
            .collect())
    }

    // ---- Proton Pass --------------------------------------------------------------------------------------------

    fn pass_env(&self) -> (String, String) {
        let dir = self.setup.state_dir.to_string_lossy().into_owned();
        (format!("{dir}/session"), dir)
    }

    async fn pass(&self, args: &[&str], token: Option<&str>) -> Result<Ran, Failed> {
        let (session, home) = self.pass_env();
        let mut env = vec![("PROTON_PASS_SESSION_DIR", session.as_str()), ("HOME", home.as_str())];
        if let Some(t) = token {
            env.push(("PROTON_PASS_PERSONAL_ACCESS_TOKEN", t));
        }
        run(&self.setup.program, args, &env).await
    }

    async fn pass_sign_in(&self, st: &mut State) -> Result<(), Failed> {
        if st.signed_in {
            return Ok(());
        }
        if !self.pass(&["info"], None).await?.ok {
            let Secret::Token(token) = &self.setup.secret else {
                return Err(failed(PasswordManagerProblem::Auth, "not a token"));
            };
            let r = self.pass(&["login"], Some(token)).await?;
            if !r.ok {
                return Err(failed(PasswordManagerProblem::Auth, r.stderr.trim()));
            }
        }
        st.signed_in = true;
        Ok(())
    }

    /// A command that, failing because the session ended, is run again after signing in anew. A failure with the
    /// session still good (a field the item does not have) is the answer itself.
    async fn pass_read(&self, st: &mut State, args: &[&str]) -> Result<Ran, Failed> {
        self.pass_sign_in(st).await?;
        let r = self.pass(args, None).await?;
        if r.ok || self.pass(&["info"], None).await?.ok {
            return Ok(r);
        }
        st.signed_in = false;
        self.pass_sign_in(st).await?;
        self.pass(args, None).await
    }

    async fn pass_field(&self, st: &mut State, reference: &str, field: &str) -> Result<String, Failed> {
        let r = self.pass_read(st, &["item", "view", &format!("pass://{reference}/{field}")]).await?;
        Ok(if r.ok { r.stdout.trim_end_matches(['\r', '\n']).to_owned() } else { String::new() })
    }

    async fn pass_list(&self, st: &mut State) -> Result<Vec<Entry>, Failed> {
        let scope = self.setup.scope.as_str();
        let mut args = vec!["item", "list"];
        if !scope.is_empty() {
            args.extend(["--vault-name", scope]);
        }
        args.extend(["--filter-type", "login", "--filter-state", "active", "--output", "json"]);
        let r = self.pass_read(st, &args).await?;
        if !r.ok {
            // A vault name the account does not show is said as such; any other failure is not.
            let missing = !scope.is_empty() && self.pass_has_vault(st, scope).await == Some(false);
            return Err(failed(if missing { PasswordManagerProblem::Scope } else { PasswordManagerProblem::Failed }, r.stderr.trim()));
        }
        let all = parse(&r.stdout)?;
        let items = match &all {
            Value::Array(a) => a.clone(),
            other => find_array(other, "items", 0).cloned().unwrap_or_default(),
        };
        Ok(items
            .iter()
            .filter_map(|it| {
                let share = text(it.get("share_id").or_else(|| it.get("shareId")));
                let id = text(it.get("id").or_else(|| it.get("item_id")).or_else(|| it.get("itemId")));
                if !is_id(&share) || !is_id(&id) {
                    return None;
                }
                let urls = find_array(it, "urls", 0).into_iter().flatten().filter_map(Value::as_str).filter(|u| !u.is_empty()).map(|u| (u.to_owned(), false)).collect();
                Some(Entry { reference: format!("{share}/{id}"), urls })
            })
            .collect())
    }

    /// Whether the account shows a vault by this name; `None` when that cannot be told.
    async fn pass_has_vault(&self, st: &mut State, name: &str) -> Option<bool> {
        let r = self.pass_read(st, &["vault", "list", "--output", "json"]).await.ok().filter(|r| r.ok)?;
        fn names(v: &Value, out: &mut Vec<String>, depth: u32) {
            if depth > 6 {
                return;
            }
            match v {
                Value::Object(o) => {
                    for (k, x) in o {
                        match x {
                            Value::String(s) if k == "name" || k == "title" => out.push(s.clone()),
                            _ => names(x, out, depth + 1),
                        }
                    }
                }
                Value::Array(a) => a.iter().for_each(|x| names(x, out, depth + 1)),
                _ => {}
            }
        }
        let mut found = vec![];
        names(&serde_json::from_str(&r.stdout).ok()?, &mut found, 0);
        Some(found.iter().any(|n| n == name))
    }
}

fn bw_login(it: &Value) -> Login {
    Login {
        username: text(it.pointer("/login/username")),
        password: text(it.pointer("/login/password")),
        totp: Some(text(it.pointer("/login/totp"))).filter(|t| !t.is_empty()),
    }
}
