//! More accounts of ChatGPT, Google and OpenCode than the server's own sign-ins: each signed in in a folder of its own,
//! chosen for a bot, and moved to when the bot's account reaches its limit. Scripts stand in for the CLIs; each keeps
//! its sign-in where it is told to, and says which one it ran on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::subscription::{SignInState, SignedAccount, Subscription};
use protocol::{AiAccount, MessageStatus};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A login holds the name of the account; one named in `full` beside the script has reached its limit, after a step for
/// words that ask for one, and one named in `sealed` cannot read a thread it did not start. The file `aged` fails one
/// turn as a connection too old to be used does. A slow turn tells that its
/// plan is used up, once the file `go` is there.
const CODEX: &str = r#"#!/bin/sh
here="$(dirname "$0")"
resumed=
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/.*"id":\([0-9]*\).*/\1/p'; }
while IFS= read -r line; do
  id=$(id_of "$line")
  case "$line" in
    *'"method":"initialize"'*) out '{"id":'$id',"result":{"userAgent":"fake"}}' ;;
    *'"method":"account/login/start"'*)
      out '{"id":'$id',"result":{"type":"chatgptDeviceCode","loginId":"l-1","userCode":"ABCD-EFGHI","verificationUrl":"https://auth.openai.com/codex/device"}}'
      echo '{"tokens":"second"}' > "$CODEX_HOME/auth.json"
      out '{"method":"account/login/completed","params":{"loginId":"l-1","success":true,"error":null}}' ;;
    *'"method":"account/read"'*) out '{"id":'$id',"result":{"account":{"type":"chatgpt","email":"x"}}}' ;;
    *'"method":"skills/list"'*) out '{"id":'$id',"result":{"data":[{"cwd":"x","skills":[]}]}}' ;;
    *'"method":"model/list"'*)
      name=$(sed 's/.*"tokens":"\([a-z]*\)".*/\1/' "$CODEX_HOME/auth.json")
      out '{"id":'$id',"result":{"data":[{"id":"gpt-'$name'","model":"gpt-'$name'","displayName":"GPT","isDefault":true,"supportedReasoningEfforts":[]}]}}' ;;
    *'"method":"thread/start"'*) out '{"id":'$id',"result":{"thread":{"id":"th-1"},"model":"gpt-a"}}' ;;
    *'"method":"thread/resume"'*) resumed=1; out '{"id":'$id',"result":{"thread":{"id":"th-1"},"model":"gpt-a"}}' ;;
    *'"method":"turn/start"'*)
      name=$(sed 's/.*"tokens":"\([a-z]*\)".*/\1/' "$CODEX_HOME/auth.json")
      out '{"id":'$id',"result":{"turn":{"id":"tu-1","status":"inProgress","items":[]}}}'
      printf '%s\n' "$line" >> "$here/prompts-$name"
      case "$line" in *'a slow one'*)
        touch "$here/slow"
        while [ ! -f "$here/go" ]; do sleep 0.05; done
        out '{"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":4000000000}}}}' ;; esac
      if rm "$here/aged" 2>/dev/null; then
        out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-1","status":"failed","items":[],"error":{"message":"websocket_connection_limit_reached: Responses websocket connection limit reached (60 minutes)"}}}}'
      elif [ "$resumed" ] && grep -qx "$name" "$here/sealed" 2>/dev/null; then
        out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-1","status":"failed","items":[],"error":{"message":"The encrypted content gAAA could not be verified. Reason: Encrypted content organization_id did not match the target organization."}}}}'
      elif grep -qx "$name" "$here/full" 2>/dev/null; then
        case "$line" in *'with a step'*)
          out '{"method":"item/started","params":{"threadId":"th-1","turnId":"tu-1","item":{"type":"commandExecution","id":"c1","command":"make all","status":"inProgress"}}}'
          out '{"method":"item/completed","params":{"threadId":"th-1","turnId":"tu-1","item":{"type":"commandExecution","id":"c1","command":"make all","status":"completed","exitCode":0}}}' ;; esac
        out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-1","status":"failed","items":[],"error":{"message":"You have hit your usage limit.","codexErrorInfo":"usageLimitExceeded"}}}}'
      else
        out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"tu-1","itemId":"m1","delta":"ran on '$name'"}}'
        out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-1","status":"completed","items":[]}}}'
      fi ;;
  esac
done
"#;

/// Keeps an account's sign-in and sessions beside the database it is told of, its own in `own` beside the script. Go's
/// limit is reached on the accounts whose folder holds `go-full`.
const OPENCODE: &str = r#"#!/bin/sh
here="$(dirname "$0")"
db="${OPENCODE_DB:-$here/own/opencode.db}"
at="$(dirname "$db")"
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p'; }
case "$1 $2" in
  "auth list")
    if [ -f "$at/cred_1" ]; then printf '[{"id":"opencode","connections":[{"type":"credential","id":"cred_1"}]}]'; else printf '[]'; fi
    exit ;;
  "auth login")
    printf 'Enter code: BCDF-GHJK\nhttps://opencode.ai/console/device?user_code=BCDF-GHJK\nWaiting for authorization...\n'
    sleep 1; touch "$db" "$at/cred_1"; exit ;;
  "auth logout") rm -f "$at/$4"; echo "$at" >> "$here/signed-out"; exit ;;
  "api GET")
    echo "$at" >> "$here/asked"
    if [ -f "$at/go-full" ]; then used=100; else used=10; fi
    printf '{"data":{"go":{"rolling":{"percent":%s,"resetsAt":4000000000000}}}}' "$used"; exit ;;
esac
OPTIONS='[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"opencode/free","options":[{"value":"opencode/free","name":"Free"},{"value":"opencode-go/big","name":"Big"}]}]'
model=opencode/free
while IFS= read -r line; do
  id=$(id_of "$line")
  case "$line" in
    *'"method":"initialize"'*)
      out '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentInfo":{"name":"OpenCode","version":"2.4.4"},"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true},"sessionCapabilities":{"resume":{}}}}}' ;;
    *'"method":"session/new"'*) out '{"jsonrpc":"2.0","id":'$id',"result":{"sessionId":"s1","configOptions":'"$OPTIONS"'}}' ;;
    *'"method":"session/resume"'*) out '{"jsonrpc":"2.0","id":'$id',"result":{"configOptions":'"$OPTIONS"'}}' ;;
    *'"method":"session/set_config_option"'*)
      case "$line" in *opencode-go/big*) model=opencode-go/big ;; esac
      out '{"jsonrpc":"2.0","id":'$id',"result":{"configOptions":'"$OPTIONS"'}}' ;;
    *'"method":"session/prompt"'*)
      if [ "$model" = opencode-go/big ] && [ -f "$at/go-full" ]; then
        case "$line" in *'with a step'*)
          out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Building."}}}}'
          out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"tool_call","toolCallId":"c1","kind":"execute","title":"make all","status":"completed"}}}' ;; esac
        out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32603,"message":"OpenCode Go 5 hour usage limit reached. Switch to a free model."}}'
      else
        printf '%s\n' "$line" >> "$at/prompts"
        out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"ran on '"$(cat "$at/name")"'"}}}}'
        out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn"}}'
      fi ;;
  esac
done
"#;

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A server whose Codex is signed in as `first`, and whose OpenCode's own account is in `own`.
async fn server(dir: &Path) -> Server {
    let (codex, opencode) = (script(dir, "codex", CODEX), script(dir, "opencode", OPENCODE));
    std::fs::create_dir_all(dir.join("login")).unwrap();
    std::fs::write(dir.join("login/auth.json"), r#"{"tokens":"first"}"#).unwrap();
    std::fs::create_dir_all(dir.join("own")).unwrap();
    for (file, text) in [("name", "first"), ("cred_1", ""), ("opencode.db", "")] {
        std::fs::write(dir.join("own").join(file), text).unwrap();
    }
    let login = dir.join("login");
    Server::start_with(&dir.join("data"), |c| {
        c.codex = engine::codex::CodexConfig { bin: codex, login_home: Some(login), transcript: None, own_sandbox: true, hidden: vec![] };
        c.agents.bins.insert("opencode".into(), opencode);
    })
    .await
}

async fn add(s: &Server, kind: &str) -> AiAccount {
    let body = json!({ "label": "Second", "kind": kind, "credential": "sign_in" }).to_string();
    let (status, body) = s.http("POST", "/api/accounts", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn subscription(s: &Server, id: &str) -> Subscription {
    let (status, body) = s.http("GET", "/api/subscriptions", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Vec<Subscription>>(&body).unwrap().into_iter().find(|x| x.id == id).unwrap()
}

/// Signs the added account in and waits until its CLI is done.
async fn sign_in(s: &Server, account: &AiAccount) -> SignedAccount {
    let (status, body) = s.http("POST", &format!("/api/subscriptions/{}/sign-in", account.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    for _ in 0..100 {
        let now = subscription(s, &account.kind).await.accounts.into_iter().find(|a| a.id == account.id).unwrap();
        if now.sign_in.as_ref().is_some_and(|i| i.state == SignInState::Done) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the sign-in did not end");
}

/// A bot of `engine` on the server's own sign-in with `backup` behind it, and its chat.
async fn bot(s: &Server, engine: &str, model: Option<&str>, backup: &str) -> protocol::Created {
    let body = json!({ "name": "Kodcu", "engine": engine, "model": model }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let made: protocol::Created = serde_json::from_str(&body).unwrap();
    let (status, body) = change(s, &made.bot.id, json!({ "backupAccounts": [backup] })).await;
    assert_eq!(status, 200, "{body}");
    made
}

async fn change(s: &Server, bot: &str, change: serde_json::Value) -> (u16, String) {
    s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &[]).await
}

async fn until(what: &str, check: impl AsyncFn() -> bool) {
    for _ in 0..200 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} did not come");
}

async fn answer(s: &Server, feed: &mut Feed, chat: &str, nonce: &str, text: &str) -> String {
    s.send(chat, nonce, text).await;
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.chat == chat && m.turn.is_some() {
            assert_eq!(m.status, MessageStatus::Done, "{:?}", m.error);
            return text_of(&m);
        }
    }
}

#[tokio::test]
async fn an_added_account_is_signed_in_beside_the_servers_own_and_goes_with_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let folder = |a: &AiAccount| dir.path().join("data/accounts").join(&a.id);
    for kind in ["codex", "opencode"] {
        let account = add(&s, kind).await;
        assert_eq!((account.kind.as_str(), account.credential.as_str()), (kind, "sign_in"));
        assert_eq!(std::fs::metadata(folder(&account)).unwrap().permissions().mode() & 0o777, 0o700, "the server's user's alone");
        let before = subscription(&s, kind).await;
        assert!(before.signed_in && !before.accounts[0].signed_in, "{before:?}");

        let after = sign_in(&s, &account).await;
        assert!(after.signed_in && after.label == "Second", "{after:?}");
        assert!(subscription(&s, kind).await.sign_in.is_none(), "the server's own sign-in is left alone");
        let (status, body) = s.http("POST", &format!("/api/subscriptions/{}/sign-out", account.id), None, &[]).await;
        assert_eq!(status, 200, "{body}");
        let now: Subscription = serde_json::from_str(&body).unwrap();
        assert!(now.signed_in && !now.accounts[0].signed_in, "only the added one is signed out: {now:?}");

        sign_in(&s, &account).await;
        let made = bot(&s, kind, None, &account.id).await;
        assert_eq!(s.http("DELETE", &format!("/api/accounts/{}", account.id), None, &[]).await.0, 204);
        assert!(!folder(&account).exists() && subscription(&s, kind).await.accounts.is_empty());
        assert!(subscription(&s, kind).await.signed_in);
        assert!(s.app.hub.bot(&made.bot.id).await.unwrap().unwrap().1.backup_accounts.is_empty());
        assert_eq!(s.http("POST", &format!("/api/subscriptions/{}/sign-in", account.id), None, &[]).await.0, 404);
    }
    assert!(std::fs::read_to_string(dir.path().join("signed-out")).unwrap().lines().count() >= 2, "an account removed is signed out first");
    assert_eq!(std::fs::read_to_string(dir.path().join("login/auth.json")).unwrap(), r#"{"tokens":"first"}"#);

    // What each kind takes: a sign-in holds no secret, and Claude's accounts have a token.
    for wrong in [
        json!({ "label": "x", "kind": "codex", "credential": "token", "secret": "t" }),
        json!({ "label": "x", "kind": "codex", "credential": "sign_in", "secret": "t" }),
        json!({ "label": "x", "kind": "claude", "credential": "sign_in" }),
        json!({ "label": "x", "kind": "other", "credential": "sign_in" }),
    ] {
        assert_eq!(s.http("POST", "/api/accounts", Some(&wrong.to_string()), &[]).await.0, 400, "{wrong}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_chatgpt_bot_at_its_limit_goes_on_with_the_backup_account_and_its_models_are_that_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "codex").await;
    sign_in(&s, &second).await;
    let other = add(&s, "opencode").await;
    let made = bot(&s, "codex", None, &second.id).await;
    assert_eq!(change(&s, &made.bot.id, json!({ "account": other.id })).await.0, 400, "another service's account");

    let models = async |query: &str| s.http("GET", &format!("/api/models/codex{query}"), None, &[]).await;
    assert!(models("").await.1.contains("gpt-first"));
    assert!(models(&format!("?account={}", second.id)).await.1.contains("gpt-second"));
    assert_eq!(models(&format!("?account={}", other.id)).await.0, 404);

    let mut feed = s.connect(None).await;
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n1", "selam").await, "ran on first");
    std::fs::write(dir.path().join("full"), "first\n").unwrap();
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n2", "selam").await, "ran on second");
    // The account at its limit is not tried again meanwhile.
    std::fs::write(dir.path().join("full"), "").unwrap();
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n3", "selam").await, "ran on second");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_whose_connection_was_too_old_is_answered_by_the_same_account_over_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "codex").await;
    sign_in(&s, &second).await;
    let made = bot(&s, "codex", None, &second.id).await;
    let mut feed = s.connect(None).await;
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n1", "selam").await, "ran on first");
    std::fs::write(dir.path().join("aged"), "").unwrap();
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n2", "devam").await, "ran on first");
    assert_eq!(std::fs::read_to_string(dir.path().join("prompts-first")).unwrap().matches("devam").count(), 2);

    // A routine's run in the main chat, whose agent is one of its own, as well.
    let body = json!({ "name": "Bak", "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "enabled": false });
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", made.bot.id), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    std::fs::write(dir.path().join("aged"), "").unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", routine.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    until("the run's end", async || {
        let (_, runs) = s.http("GET", &format!("/api/routines/{}/runs", routine.id), None, &[]).await;
        assert!(!runs.contains("\"failed\""), "{runs}");
        runs.contains("\"done\"")
    })
    .await;
    assert!(!dir.path().join("aged").exists(), "the run met the old connection");
    s.shutdown().await;
}

#[tokio::test]
async fn an_opencode_bot_at_gos_limit_carries_its_work_to_the_backup_and_a_free_model_stays() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "opencode").await;
    sign_in(&s, &second).await;
    let folder = dir.path().join("data/accounts").join(&second.id);
    std::fs::write(folder.join("name"), "second").unwrap();
    let go = bot(&s, "opencode", Some("opencode-go/big"), &second.id).await;
    let free = bot(&s, "opencode", Some("opencode/free"), &second.id).await;

    let mut feed = s.connect(None).await;
    assert_eq!(answer(&s, &mut feed, &go.chat.id, "n1", "remember the blue door").await, "ran on first");
    std::fs::write(dir.path().join("own/go-full"), "").unwrap();
    let said = answer(&s, &mut feed, &go.chat.id, "n2", "build it with a step").await;
    assert!(said.contains("Building.") && said.ends_with("ran on second"), "{said}");
    // The session stays with the first account: the second is told the chat, what was asked and what was done.
    let told = std::fs::read_to_string(folder.join("prompts")).unwrap();
    for part in ["remember the blue door", "Carry on from where you stopped", "build it with a step", "Building.", "make all"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert_eq!(answer(&s, &mut feed, &go.chat.id, "n3", "selam").await, "ran on second");
    // Go's limit is not the account's: a free model goes on where it was.
    assert_eq!(answer(&s, &mut feed, &free.chat.id, "n4", "selam").await, "ran on first");
    s.shutdown().await;
}

#[tokio::test]
async fn without_the_servers_own_sign_in_a_bot_runs_on_an_account_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    std::fs::remove_file(dir.path().join("login/auth.json")).unwrap();
    add(&s, "codex").await;
    let second = add(&s, "codex").await;
    assert!(sign_in(&s, &second).await.signed_in);
    let (status, body) = s.http("GET", "/api/models/codex", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("gpt-second"), "{body}");

    let (_, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Kodcu", "engine": "codex" }).to_string()), &[]).await;
    let made: protocol::Created = serde_json::from_str(&body).unwrap();
    assert_eq!(made.bot.account.as_deref(), Some(second.id.as_str()));
    let mut feed = s.connect(None).await;
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n1", "hi").await, "ran on second");
    let (_, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Yazar" }).to_string()), &[]).await;
    let other: protocol::Created = serde_json::from_str(&body).unwrap();
    let (status, body) = change(&s, &other.bot.id, json!({ "engine": "codex" })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().account.as_deref(), Some(second.id.as_str()));
    s.shutdown().await;
}

#[tokio::test]
async fn a_new_sign_in_after_a_limit_is_used_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "codex").await;
    sign_in(&s, &second).await;
    let made = bot(&s, "codex", None, &second.id).await;
    let mut feed = s.connect(None).await;
    std::fs::write(dir.path().join("full"), "first\n").unwrap();
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n1", "selam").await, "ran on second");

    let (status, body) = s.http("POST", "/api/subscriptions/codex/sign-in", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    until("the sign-in", async || subscription(&s, "codex").await.sign_in.is_some_and(|i| i.state == SignInState::Done)).await;
    std::fs::write(dir.path().join("login/auth.json"), r#"{"tokens":"third"}"#).unwrap();
    assert_eq!(answer(&s, &mut feed, &made.chat.id, "n2", "selam").await, "ran on third", "the old account's rest is over");
    s.shutdown().await;
}

#[tokio::test]
async fn a_thread_another_chatgpt_account_cannot_read_goes_on_in_a_new_one_told_the_work() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "codex").await;
    sign_in(&s, &second).await;
    std::fs::write(dir.path().join("sealed"), "second\n").unwrap();
    let mut feed = s.connect(None).await;
    // At the limit before anything was done, and after a step.
    for (n, text) in ["just answer", "build it with a step"].into_iter().enumerate() {
        s.app.runners.resting.free("codex", "codex");
        std::fs::write(dir.path().join("full"), "").unwrap();
        let _ = std::fs::remove_file(dir.path().join("prompts-second"));
        let made = bot(&s, "codex", None, &second.id).await;
        assert_eq!(answer(&s, &mut feed, &made.chat.id, &format!("a{n}"), "remember the blue door").await, "ran on first");
        std::fs::write(dir.path().join("full"), "first\n").unwrap();
        let said = answer(&s, &mut feed, &made.chat.id, &format!("b{n}"), text).await;
        assert!(said.ends_with("ran on second"), "{said}");
        let told = std::fs::read_to_string(dir.path().join("prompts-second")).unwrap();
        let last = told.lines().last().unwrap();
        assert!(last.contains("remember the blue door") && last.contains(text), "{last}");
        assert_eq!(last.contains("Carry on from where you stopped") && last.contains("[step: bash, done]"), n == 1, "{last}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn what_a_running_turn_tells_of_its_plan_is_its_own_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "codex").await;
    sign_in(&s, &second).await;
    let made = bot(&s, "codex", None, &second.id).await;
    let mut feed = s.connect(None).await;
    s.send(&made.chat.id, "n1", "a slow one").await;
    until("the turn", async || dir.path().join("slow").exists()).await;
    // Another chat meets the limit meanwhile: a turn starting now would go to the backup.
    s.app.runners.resting.rest("codex", server::now_ms() + 3_600_000);
    std::fs::write(dir.path().join("go"), "").unwrap();
    feed.until_bot_message().await;
    let full = |account: &str| s.app.plan.of(account).is_some_and(|p| p.windows.iter().any(|w| w.used == Some(1.0)));
    assert!(full("codex") && !full(&second.id), "{:?}", s.app.plan.all());
    s.shutdown().await;
}

#[tokio::test]
async fn gos_limit_holds_a_routine_by_the_routines_model_not_the_bots() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let (_, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Kodcu", "engine": "opencode", "model": "opencode-go/big" }).to_string()), &[]).await;
    let made: protocol::Created = serde_json::from_str(&body).unwrap();
    let body = json!({ "name": "Bak", "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "enabled": false, "settings": { "model": "opencode/free" } });
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", made.bot.id), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    s.app.runners.resting.rest("opencode/opencode-go", server::now_ms() + 3_600_000);
    let held = async |chat: &str| {
        let row = s.app.hub.chat(chat).await.unwrap().unwrap();
        server::plan_gate::held_until(&s.app, &row, server::now_ms()).await.is_some()
    };
    assert!(held(&made.chat.id).await, "the bot's own model is Go's");
    assert!(!held(&routine.chat).await, "the routine's is free");
    s.shutdown().await;
}

#[tokio::test]
async fn opencode_is_not_asked_for_its_plan_while_another_turn_runs_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let second = add(&s, "opencode").await;
    let made = bot(&s, "opencode", None, &second.id).await;
    let row = s.app.hub.chat(&made.chat.id).await.unwrap().unwrap();
    let asked = || std::fs::read_to_string(dir.path().join("asked")).unwrap_or_default().lines().count();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    s.app.plan.refresh_on(&s.app, "opencode", "opencode", Some("another")).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(asked(), 0, "its turn may be renewing the login");
    // The turn that ends is no reason to wait, and the question left out before is not counted as asked.
    s.app.plan.refresh_on(&s.app, "opencode", "opencode", Some(&made.chat.id)).await;
    until("the question", async || asked() == 1).await;
    s.shutdown().await;
}

#[tokio::test]
async fn at_its_start_the_server_takes_other_services_accounts_from_bots_and_removes_sign_ins_of_none() {
    let dir = tempfile::tempdir().unwrap();
    let s = server(dir.path()).await;
    let kept = add(&s, "codex").await;
    let (status, body) = s.http("POST", "/api/accounts", Some(&json!({ "label": "Claude", "credential": "token", "secret": "t" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let claudes: AiAccount = serde_json::from_str(&body).unwrap();
    let moved = bot(&s, "codex", None, &kept.id).await;
    let own = bot(&s, "claude", None, &claudes.id).await;
    // As a server before this one left a bot moved from Claude.
    let left = protocol::UpdateBot { account: Some(claudes.id.clone()), backup_accounts: Some(vec![claudes.id.clone(), "default".into(), kept.id.clone()]), ..Default::default() };
    s.app.hub.update_bot(&moved.bot.id, &left).await.unwrap();
    s.shutdown().await;
    let accounts = dir.path().join("data/accounts");
    let gone = accounts.join(server::new_id());
    std::fs::create_dir_all(&gone).unwrap();
    std::fs::write(gone.join("opencode.db"), "").unwrap();
    std::fs::write(gone.join("cred_1"), "").unwrap();

    let s = server(dir.path()).await;
    let bot = async |id: &str| s.app.hub.bot(id).await.unwrap().unwrap().1;
    until("the bot", async || bot(&moved.bot.id).await.account.is_none()).await;
    assert_eq!(bot(&moved.bot.id).await.backup_accounts, ["default".to_owned(), kept.id.clone()]);
    assert_eq!(bot(&own.bot.id).await.backup_accounts, std::slice::from_ref(&claudes.id), "a Claude bot keeps its own");
    until("the folder", async || !gone.exists()).await;
    assert!(accounts.join(&kept.id).is_dir(), "an account's folder stays");
    assert!(std::fs::read_to_string(dir.path().join("signed-out")).unwrap().contains(gone.file_name().unwrap().to_str().unwrap()), "signed out first");
    s.shutdown().await;
}
