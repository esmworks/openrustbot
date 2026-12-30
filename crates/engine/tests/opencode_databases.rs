//! A chat's OpenCode runs on its own database: the server copies the sign-in's credentials and, for a chat that
//! already had one, the session into it before starting the agent; a failure leaves the agent on the sign-in's own
//! database as before. A script speaks both the helper commands and the protocol.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

use engine::agents::{self, Agent, AgentsConfig};
use engine::{ChatSetup, End, Event};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

const FAKE: &str = r#"
LOG="$DIR/calls"
echo "ARGS $* DB=${OPENCODE_DB-}" >> "$LOG"
case "$1" in
  auth)
    case "$2" in
      export)
        [ -f "$DIR/fail-export" ] && { echo "no export" >&2; exit 1; }
        cat "$DIR/credentials.json"; exit 0 ;;
      import)
        [ -f "$DIR/fail-import" ] && { echo "no import" >&2; exit 1; }
        cp "$4" "${OPENCODE_DB}.imported"; : > "$OPENCODE_DB"; exit 0 ;;
    esac ;;
  session)
    case "$2" in
      export)
        [ -f "$DIR/fail-session" ] && { echo "no session export" >&2; exit 1; }
        cat "$DIR/sessions/$3.json" 2>/dev/null || exit 1; exit 0 ;;
      import)
        [ -f "$DIR/fail-session-import" ] && { echo "no session import" >&2; exit 1; }
        cp "$6" "${OPENCODE_DB}.session"; : > "$OPENCODE_DB"; exit 0 ;;
    esac ;;
esac
ACP="$DIR/acp.log"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$ACP"
  id=$(printf '%s' "$line" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true},"sessionCapabilities":{"resume":{}}},"authMethods":[],"agentInfo":{"name":"Fake","version":"2.4.4"}}}\n' "$id" ;;
    *'"method":"session/resume"'*|*'"method":"session/load"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
    *'"method":"session/new"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"new-session","configOptions":[]}}\n' "$id" ;;
    *'"method":"session/prompt"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
  esac
done
"#;

const CREDENTIALS: &str = r#"[
  {"id":"cred_1","integrationID":"opencode","label":"OpenCode","active":true,"value":{"type":"key","key":"first-key"}}
]"#;

struct Rig {
    dir: TempDir,
    config: AgentsConfig,
    setup: ChatSetup,
    db: PathBuf,
}

fn rig(session: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let bin = root.join("opencode");
    let script = format!("#!/bin/sh\nDIR='{}'\n{FAKE}", root.display());
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(root.join("credentials.json"), CREDENTIALS).unwrap();
    std::fs::create_dir_all(root.join("sessions")).unwrap();
    std::fs::write(root.join("sessions/old-session.json"), r#"{"info":{"id":"old-session"},"messages":[]}"#).unwrap();
    let data = root.join("data");
    let private = data.join("private").join("chat");
    let workdir = root.join("work");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::create_dir_all(&workdir).unwrap();
    let db = private.join("opencode").join("opencode.db");
    let setup = ChatSetup {
        workdir,
        private_dir: private.clone(),
        server_dir: data,
        session_id: "ours-1".into(),
        opencode_db: Some(db.clone()),
        ..Default::default()
    };
    if session {
        std::fs::write(private.join("acp-opencode-session"), "ours-1 old-session \n").unwrap();
    }
    let mut config = AgentsConfig::default();
    config.bins.insert("opencode".into(), bin);
    config.cancel_grace = Some(Duration::from_millis(400));
    Rig { dir, config, setup, db }
}

impl Rig {
    fn driver(&self) -> Agent {
        Agent::new(self.config.clone(), agents::spec("opencode").unwrap(), self.setup.clone())
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn acp(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("acp.log")).unwrap_or_default()
    }

    fn count(&self, what: &str) -> usize {
        self.calls().iter().filter(|l| l.contains(what)).count()
    }
}

async fn turn(agent: &mut Agent) {
    agent.start_turn("hello").await.unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), agent.next_event()).await.expect("a turn ends").unwrap();
        if let Event::Ended(end) = event {
            assert_eq!(end, End::Done);
            return;
        }
    }
}

fn assert_same_file(a: &Path, b: &Path) {
    assert_eq!(std::fs::read_to_string(a).unwrap(), std::fs::read_to_string(b).unwrap());
}

#[tokio::test]
async fn a_new_database_holds_the_sign_in_credentials_and_the_chats_session() {
    let rig = rig(true);
    let mut agent = rig.driver();
    turn(&mut agent).await;
    agent.close().await;

    let db = rig.db.display().to_string();
    let calls = rig.calls();
    assert_eq!(calls.len(), 5, "{calls:#?}");
    assert!(calls[0].starts_with("ARGS auth export --standalone DB="), "the source is the sign-in's own: {}", calls[0]);
    assert!(calls[1].starts_with("ARGS auth import --standalone ") && calls[1].ends_with(&format!("DB={db}")), "{}", calls[1]);
    assert!(calls[2].starts_with("ARGS session export old-session --standalone DB="), "{}", calls[2]);
    assert!(calls[3].starts_with("ARGS session import --standalone --directory ") && calls[3].ends_with(&format!("DB={db}")), "{}", calls[3]);
    assert_eq!(calls[4], format!("ARGS acp DB={db}"));

    assert_same_file(&rig.dir.path().join("credentials.json"), &PathBuf::from(format!("{db}.imported")));
    let imported = std::fs::read_to_string(format!("{db}.session")).unwrap();
    assert!(imported.contains(r#""id":"old-session""#), "{imported}");
    let acp = rig.acp();
    assert!(acp.contains(r#""method":"session/resume""#) && acp.contains(r#""sessionId":"old-session""#), "{acp}");
    let dir = rig.db.parent().unwrap();
    assert!(dir.join("ready").is_file() && dir.join("credentials.sha256").is_file());
    // The scratch folder the copy commands ran in is gone.
    let left: Vec<_> = std::fs::read_dir(rig.dir.path().join("data/private")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, [std::ffi::OsString::from("chat")]);
}

#[tokio::test]
async fn changed_credentials_are_copied_again_but_the_session_is_not() {
    let rig = rig(true);
    let mut agent = rig.driver();
    turn(&mut agent).await;
    agent.close().await;
    assert_eq!((rig.count("ARGS auth import"), rig.count("ARGS session import")), (1, 1));

    let changed = r#"[
      {"id":"cred_1","integrationID":"opencode","label":"OpenCode","active":true,"value":{"type":"key","key":"second-key"}}
    ]"#;
    std::fs::write(rig.dir.path().join("credentials.json"), changed).unwrap();
    let mut agent = rig.driver();
    turn(&mut agent).await;
    agent.close().await;
    assert_eq!((rig.count("ARGS auth import"), rig.count("ARGS session import")), (2, 1));
    assert_eq!(std::fs::read_to_string(format!("{}.imported", rig.db.display())).unwrap(), changed);

    // Nothing changed since: the credentials are read and compared, but not imported again.
    let mut agent = rig.driver();
    turn(&mut agent).await;
    agent.close().await;
    assert_eq!((rig.count("ARGS auth export"), rig.count("ARGS auth import"), rig.count("ARGS session import")), (3, 2, 1));
    assert_eq!(rig.count(&format!("ARGS acp DB={}", rig.db.display())), 3);
}

#[tokio::test]
async fn a_chat_without_a_session_only_gets_the_credentials() {
    let rig = rig(false);
    let mut agent = rig.driver();
    turn(&mut agent).await;
    agent.close().await;
    let calls = rig.calls();
    assert!(calls.iter().any(|l| l.starts_with("ARGS auth export")) && calls.iter().any(|l| l.starts_with("ARGS auth import")));
    assert!(!calls.iter().any(|l| l.starts_with("ARGS session ")), "{calls:#?}");
    let acp = rig.acp();
    assert!(acp.contains(r#""method":"session/new""#), "{acp}");
}

#[tokio::test]
async fn a_failed_copy_leaves_the_agent_on_the_sign_ins_database() {
    for (flag, stage) in [("fail-export", "no export"), ("fail-import", "no import"), ("fail-session", "no session export"), ("fail-session-import", "no session import")] {
        let rig = rig(true);
        std::fs::write(rig.dir.path().join(flag), "").unwrap();
        let mut agent = rig.driver();
        turn(&mut agent).await;
        agent.close().await;

        assert!(!rig.db.exists(), "{stage}: no half-made database stays");
        assert!(!rig.db.parent().unwrap().join("ready").exists(), "{stage}");
        let calls = rig.calls();
        assert_eq!(calls.last().map(String::as_str), Some("ARGS acp DB="), "{stage}: {calls:#?}");
        assert!(rig.acp().contains(r#""method":"session/resume""#), "{stage}: the old session is still used in the sign-in's database");
        // The source session file is untouched, so the next start can try the copy again.
        assert_eq!(std::fs::read_to_string(rig.setup.private_dir.join("acp-opencode-session")).unwrap(), "ours-1 old-session \n");
    }
}

#[tokio::test]
async fn an_added_accounts_database_is_the_source_and_the_chat_keeps_its_own() {
    let mut rig = rig(true);
    let account = rig.dir.path().join("accounts").join("acc-1");
    std::fs::create_dir_all(&account).unwrap();
    std::fs::write(rig.setup.private_dir.join("acp-opencode-session"), "ours-1 old-session acc-1\n").unwrap();
    rig.config.account = Some(account.clone());
    let mut agent = rig.driver();
    turn(&mut agent).await;
    agent.close().await;

    let source = account.join("opencode.db").display().to_string();
    let target = rig.db.display().to_string();
    let calls = rig.calls();
    assert!(calls[0].starts_with(&format!("ARGS auth export --standalone DB={source}")), "{}", calls[0]);
    assert!(calls[1].starts_with("ARGS auth import --standalone ") && calls[1].ends_with(&format!("DB={target}")), "{}", calls[1]);
    assert!(calls[2].starts_with(&format!("ARGS session export old-session --standalone DB={source}")), "{}", calls[2]);
    assert!(calls[3].starts_with("ARGS session import --standalone --directory ") && calls[3].ends_with(&format!("DB={target}")), "{}", calls[3]);
    assert_eq!(calls[4], format!("ARGS acp DB={target}"));
}
