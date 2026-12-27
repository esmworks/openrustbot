//! The server's sign-ins to the subscriptions, against scripts that sign in the way the CLIs do: Codex with a device
//! code over its app-server, OpenCode with one it prints, Claude Code with a link and a pasted code, and their
//! sign-outs. Only the owner and the
//! admins reach them.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Server;
use protocol::subscription::{SignInState, Subscription};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

const CODEX: &str = r#"#!/bin/sh
id_of() { printf '%s' "$1" | sed -n 's/.*"id":\([0-9]*\).*/\1/p'; }
while IFS= read -r line; do
  id=$(id_of "$line")
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{"id":'$id',"result":{"userAgent":"fake"}}' ;;
    *'"method":"account/login/start"'*)
      printf '%s\n' '{"id":'$id',"result":{"type":"chatgptDeviceCode","loginId":"l-1","userCode":"ABCD-EFGHI","verificationUrl":"https://auth.openai.com/codex/device"}}'
      sleep 1
      echo '{"tokens":"login"}' > "$CODEX_HOME/auth.json"
      printf '%s\n' '{"method":"account/login/completed","params":{"loginId":"l-1","success":true,"error":null}}' ;;
    *'"method":"account/read"'*) printf '%s\n' '{"id":'$id',"result":{"account":{"type":"chatgpt","email":"x"}}}' ;;
  esac
done
"#;

const CLAUDE: &str = r#"#!/bin/sh
dir="${CLAUDE_CONFIG_DIR:?}"
case "$1 $2" in
  "auth status") echo asked >> "$dir/asked"; if [ -f "$dir/signed-in" ]; then echo '{"loggedIn":true}'; else echo '{"loggedIn":false}'; fi ;;
  "auth login")
    printf 'If the browser did not open, visit:\nhttps://claude.ai/oauth/authorize?x=1\nPaste code here if prompted > '
    read code
    if [ "$code" = "good-code" ]; then touch "$dir/signed-in"; echo "Login successful."; else echo "Invalid code"; exit 1; fi ;;
  "auth logout") rm -f "$dir/signed-in"; echo "Successfully logged out." ;;
esac
"#;

/// Keeps two accounts of its own, one of them there before, and another provider's key; each command counted.
const OPENCODE: &str = r#"#!/bin/sh
dir="$(dirname "$0")"
case "$*" in *--standalone*) ;; *) echo "would leave a service running"; exit 1 ;; esac
[ -n "$OPENCODE_CONFIG_DIR" ] && [ "$OPENCODE_DISABLE_PROJECT_CONFIG" = 1 ] || exit 1
case "$1 $2" in
  "auth list")
    echo asked >> "$dir/oc-asked"
    own=""
    for f in "$dir"/oc-cred_*; do [ -f "$f" ] && own="$own$(printf ',{"type":"credential","id":"%s"}' "${f##*/oc-}")"; done
    printf '[{"id":"openai","connections":[{"type":"credential","id":"cred_theirs"}]},{"id":"opencode","connections":[%s]}]' "${own#,}" ;;
  "auth login")
    [ "$3 $4 $5" = "opencode --method device" ] || exit 1
    printf 'Enter code: BCDF-GHJK\nhttps://opencode.ai/console/device?user_code=BCDF-GHJK\nWaiting for authorization...\n'
    sleep 1; touch "$dir/oc-cred_1" "$dir/oc-cred_2" ;;
  "auth logout") [ "$3" = opencode ] && rm "$dir/oc-$4" ;;
esac
"#;

fn script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

async fn list(s: &Server) -> Vec<Subscription> {
    let (status, body) = s.http("GET", "/api/subscriptions", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn one(s: &Server, id: &str) -> Subscription {
    list(s).await.into_iter().find(|x| x.id == id).unwrap()
}

/// The subscription once its sign-in has ended.
async fn ended(s: &Server, id: &str) -> Subscription {
    for _ in 0..100 {
        let x = one(s, id).await;
        if x.sign_in.as_ref().is_some_and(|i| matches!(i.state, SignInState::Done | SignInState::Failed)) {
            return x;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the {id} sign-in did not end");
}

#[tokio::test]
async fn the_owner_signs_codex_in_with_a_device_code_and_claude_with_a_pasted_code() {
    let dir = tempfile::tempdir().unwrap();
    let (codex, claude) = (script(dir.path(), "codex", CODEX), script(dir.path(), "claude", CLAUDE));
    let (codex_home, claude_dir) = (dir.path().join("codex-login"), dir.path().join("claude-config"));
    std::fs::create_dir_all(&claude_dir).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.codex = engine::codex::CodexConfig { bin: codex, login_home: Some(codex_home.clone()), transcript: None, own_sandbox: true, hidden: vec![] };
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig {
            bin: claude,
            model: None,
            config_dir: Some(claude_dir.clone()),
            scrub_env: true,
            transcript: None,
            sandbox: None,
        });
    })
    .await;

    let all = list(&s).await;
    assert_eq!(all.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["claude", "codex", "antigravity", "opencode"]);
    assert!(all.iter().all(|x| !x.signed_in && x.sign_in.is_none()));
    assert!(all[0].installed && all[1].installed && !all[2].installed && !all[3].installed, "the last two are not downloaded here");

    // Codex: a device code to enter on OpenAI's page, and Codex hears back on its own.
    let (status, body) = s.http("POST", "/api/subscriptions/codex/sign-in", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let started: Subscription = serde_json::from_str(&body).unwrap();
    let shown = started.sign_in.unwrap();
    assert_eq!((shown.url.as_str(), shown.code.as_deref()), ("https://auth.openai.com/codex/device", Some("ABCD-EFGHI")));
    let codex = ended(&s, "codex").await;
    assert_eq!(codex.sign_in.unwrap().state, SignInState::Done);
    assert!(codex.signed_in && codex_home.join("auth.json").is_file(), "the login is in the login home");

    // Claude: a link, and the code the page shows pasted back; a wrong one is refused with the CLI's reason.
    let (status, body) = s.http("POST", "/api/subscriptions/claude/sign-in", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let shown = serde_json::from_str::<Subscription>(&body).unwrap().sign_in.unwrap();
    assert_eq!((shown.url.as_str(), shown.code), ("https://claude.ai/oauth/authorize?x=1", None));
    let (status, body) = s.http("POST", "/api/subscriptions/claude/code", Some(r#"{"code":"wrong"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let failed = ended(&s, "claude").await.sign_in.unwrap();
    assert_eq!(failed.state, SignInState::Failed);
    assert!(failed.error.as_deref().unwrap_or("").contains("Invalid code"), "{failed:?}");

    s.http("POST", "/api/subscriptions/claude/sign-in", None, &[]).await;
    let (status, body) = s.http("POST", "/api/subscriptions/claude/code", Some(r#"{"code":"  good-code "}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let claude = ended(&s, "claude").await;
    assert_eq!(claude.sign_in.unwrap().state, SignInState::Done);
    assert!(claude.signed_in);
    // While the ended sign-in is shown, the list is read again and again: Claude Code is asked once, not each time.
    let asked = || std::fs::read_to_string(claude_dir.join("asked")).unwrap_or_default().lines().count();
    let before = asked();
    for _ in 0..3 {
        assert!(one(&s, "claude").await.signed_in);
    }
    assert_eq!(asked(), before, "the answer is kept while the ended sign-in is shown");
    let (status, body) = s.http("POST", "/api/subscriptions/claude/code", Some(r#"{"code":"again"}"#), &[]).await;
    assert_eq!(status, 400, "a finished sign-in takes no code: {body}");

    // Ended sign-ins are forgotten when the app closes them; one that is not there cannot start.
    assert_eq!(s.http("DELETE", "/api/subscriptions/claude/sign-in", None, &[]).await.0, 204);
    assert!(one(&s, "claude").await.sign_in.is_none());

    // Signing out ends each login: Claude Code is asked to, and Codex's login file is gone either way.
    let (status, body) = s.http("POST", "/api/subscriptions/claude/sign-out", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!serde_json::from_str::<Subscription>(&body).unwrap().signed_in && !claude_dir.join("signed-in").exists());
    let (status, body) = s.http("POST", "/api/subscriptions/codex/sign-out", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!serde_json::from_str::<Subscription>(&body).unwrap().signed_in && !codex_home.join("auth.json").exists());
    assert_eq!(s.http("POST", "/api/subscriptions/antigravity/sign-out", None, &[]).await.0, 400, "a CLI that is not there");
    let (status, body) = s.http("POST", "/api/subscriptions/antigravity/sign-in", None, &[]).await;
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("Antigravity"), "{body}");
    assert_eq!(s.http("POST", "/api/subscriptions/other/sign-in", None, &[]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn opencode_is_signed_in_with_a_device_code_and_out_of_its_own_accounts_alone() {
    let dir = tempfile::tempdir().unwrap();
    let bin = script(dir.path(), "opencode", OPENCODE);
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.agents.bins.insert("opencode".into(), bin);
    })
    .await;
    let before = one(&s, "opencode").await;
    assert!(before.installed && !before.signed_in, "another provider's key is no account of OpenCode's: {before:?}");
    let (status, body) = s.http("POST", "/api/subscriptions/opencode/sign-in", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let shown = serde_json::from_str::<Subscription>(&body).unwrap().sign_in.unwrap();
    assert_eq!((shown.url.as_str(), shown.code.as_deref()), ("https://opencode.ai/console/device?user_code=BCDF-GHJK", Some("BCDF-GHJK")));
    let done = ended(&s, "opencode").await;
    assert_eq!(done.sign_in.unwrap().state, SignInState::Done);
    assert!(done.signed_in);
    let asked = || std::fs::read_to_string(dir.path().join("oc-asked")).unwrap().lines().count();
    let before = asked();
    for _ in 0..3 {
        assert!(one(&s, "opencode").await.signed_in);
    }
    assert_eq!(asked(), before, "the answer is kept, as each starts a server");
    let (status, body) = s.http("POST", "/api/subscriptions/opencode/sign-out", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!serde_json::from_str::<Subscription>(&body).unwrap().signed_in);
    assert!(!dir.path().join("oc-cred_1").exists() && !dir.path().join("oc-cred_2").exists(), "out of both");
    s.shutdown().await;
}

#[tokio::test]
async fn claude_code_that_gives_no_status_once_is_asked_again_rather_than_counted_signed_out() {
    let dir = tempfile::tempdir().unwrap();
    // The first status call prints nothing, as a CLI busy updating itself may; the second answers.
    let claude = script(
        dir.path(),
        "claude",
        r#"#!/bin/sh
dir="${CLAUDE_CONFIG_DIR:?}"
if [ "$1 $2" = "auth status" ]; then
  if [ -f "$dir/asked" ]; then echo '{"loggedIn":true}'; else touch "$dir/asked"; fi
fi
"#,
    );
    let claude_dir = dir.path().join("claude-config");
    std::fs::create_dir_all(&claude_dir).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig {
            bin: claude,
            model: None,
            config_dir: Some(claude_dir.clone()),
            scrub_env: true,
            transcript: None,
            sandbox: None,
        });
    })
    .await;
    assert!(one(&s, "claude").await.signed_in);
    s.shutdown().await;
}

#[tokio::test]
async fn someone_who_is_not_the_owner_or_an_admin_sees_which_are_signed_in_and_nothing_more() {
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let ada = [("Authorization", "Bearer d-ada.ada-secret")];
    // A CLI the server could not install says why, to the owner only.
    s.app.install_errors.lock().unwrap().insert("antigravity".into(), "install antigravity 1.0: the download answered 502".into());
    let owners = one(&s, "antigravity").await;
    assert!(!owners.installed && owners.install_error.as_deref().is_some_and(|e| e.contains("502")), "{owners:?}");
    let (status, body) = s.http("GET", "/api/subscriptions", None, &ada).await;
    assert_eq!(status, 200, "{body}");
    let seen: Vec<Subscription> = serde_json::from_str(&body).unwrap();
    assert_eq!(seen.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["claude", "codex", "antigravity", "opencode"]);
    assert!(seen.iter().all(|x| x.sign_in.is_none() && x.install_error.is_none()));
    assert_eq!(s.http("POST", "/api/subscriptions/codex/sign-in", None, &ada).await.0, 403);
    assert_eq!(s.http("POST", "/api/subscriptions/claude/code", Some(r#"{"code":"x"}"#), &ada).await.0, 403);
    assert_eq!(s.http("DELETE", "/api/subscriptions/claude/sign-in", None, &ada).await.0, 403);
    assert_eq!(s.http("POST", "/api/subscriptions/claude/sign-out", None, &ada).await.0, 403);
    s.shutdown().await;
}
