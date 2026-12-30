//! A chat's OpenCode runs on a database of its own while the sign-in's holds only keys: they and the chat's session are
//! brought there before the agent starts, keys that change or go do so there too, and where that cannot be done the
//! agent runs on the sign-in's database. The script stands in for OpenCode and keeps to what it was seen to do: an import
//! passes over an id that is there and removes none, and a session is found only in the database it is in.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

use engine::agents::{self, Agent, AgentsConfig};
use engine::{ChatSetup, End, Event};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::TempDir;

/// Its database is a text file: a line of JSON for a credential, `session <id>`, and `turn <session> <words>`.
const FAKE: &str = r#"
DB="${OPENCODE_DB:-$DIR/sign-in.db}"
echo "$1 $2 $DB" >> "$DIR/calls"
[ -f "$DIR/fail-$1-$2" ] && { echo "refused" >&2; exit 1; }
[ -f "$DB" ] || : > "$DB" || exit 1
case "$1 $2" in
  "auth export")
    echo '['; grep '^{' "$DB" | sed '$!s/$/,/'; echo ']'; exit 0 ;;
  "auth import")
    grep '^{' "$4" | sed 's/,$//' | while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed 's/^{"id":"\([^"]*\)".*/\1/')
      grep -q "^{\"id\":\"$id\"" "$DB" || printf '%s\n' "$line" >> "$DB"
    done; exit 0 ;;
  "session export")
    grep -q "^session $3\$" "$DB" || { echo "Session not found: $3" >&2; exit 1; }
    grep -E "^(session|turn) $3( |\$)" "$DB"; exit 0 ;;
  "session import")
    grep -q "^$(head -1 "$6")\$" "$DB" || cat "$6" >> "$DB"; exit 0 ;;
esac
session=
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true},"sessionCapabilities":{"resume":{}}},"authMethods":[],"agentInfo":{"name":"Fake","version":"2.4.4"}}}\n' "$id" ;;
    *'"method":"session/resume"'*)
      session=$(printf '%s' "$line" | sed 's/.*"sessionId":"\([^"]*\)".*/\1/')
      if grep -q "^session $session\$" "$DB"; then printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
      else printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32602,"message":"session not found"}}\n' "$id"; fi ;;
    *'"method":"session/new"'*)
      session="ses_$$"; echo "session $session" >> "$DB"
      printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"%s","configOptions":[]}}\n' "$id" "$session" ;;
    *'"method":"session/prompt"'*)
      printf 'turn %s %s\n' "$session" "$(printf '%s' "$line" | sed 's/.*"text":"\(.*\)"}\].*/\1/')" >> "$DB"
      printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
  esac
done
"#;

struct Rig {
    dir: TempDir,
    config: AgentsConfig,
    setup: ChatSetup,
    db: PathBuf,
}

fn key(id: &str, key: &str) -> String {
    format!(r#"{{"id":"{id}","integrationID":"openrouter","label":"k","active":true,"value":{{"type":"key","key":"{key}"}}}}"#)
}

fn account(id: &str) -> String {
    format!(r#"{{"id":"{id}","integrationID":"opencode","label":"a","active":true,"value":{{"type":"oauth","refresh":"once","access":"a","expires":1}}}}"#)
}

impl Rig {
    fn new() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let bin = root.join("opencode");
        std::fs::write(&bin, format!("#!/bin/sh\nDIR='{}'\n{FAKE}", root.display())).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let data = root.join("data");
        let private = data.join("private").join("chat");
        std::fs::create_dir_all(&private).unwrap();
        let db = private.join("opencode").join("opencode.db");
        let setup = ChatSetup {
            workdir: root.join("work"),
            private_dir: private,
            server_dir: data,
            session_id: "ours-1".into(),
            opencode_db: Some(db.clone()),
            ..Default::default()
        };
        let mut config = AgentsConfig::default();
        config.bins.insert("opencode".into(), bin);
        config.cancel_grace = Some(Duration::from_millis(400));
        let rig = Rig { dir, config, setup, db };
        rig.sign_in(&[&key("cred_1", "first")]);
        rig
    }

    fn sign_in_db(&self) -> PathBuf {
        self.config.account.as_ref().map_or(self.dir.path().join("sign-in.db"), |a| a.join("opencode.db"))
    }

    /// Makes `list` all the credentials the sign-in's database holds; its sessions stay.
    fn sign_in(&self, list: &[&str]) {
        let old = std::fs::read_to_string(self.sign_in_db()).unwrap_or_default();
        let kept = old.lines().filter(|l| !l.starts_with('{'));
        let text: String = list.iter().copied().chain(kept).map(|l| format!("{l}\n")).collect();
        std::fs::write(self.sign_in_db(), text).unwrap();
    }

    /// A process of its own answers `text`, told `recap` should the session be lost.
    async fn turn(&self, text: &str) {
        let mut agent = Agent::new(self.config.clone(), agents::spec("opencode").unwrap(), self.setup.clone());
        agent.set_recap(Some("RECAP".into()));
        agent.start_turn(text).await.unwrap();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(20), agent.next_event()).await.expect("a turn ends").unwrap();
            if let Event::Ended(end) = event {
                assert_eq!(end, End::Done);
                break;
            }
        }
        agent.close().await;
    }

    fn fail(&self, command: &str, fails: bool) {
        let at = self.dir.path().join(format!("fail-{command}"));
        if fails { std::fs::write(at, "").unwrap() } else { std::fs::remove_file(at).unwrap() }
    }

    /// The database the last agent ran on.
    fn ran_on(&self) -> PathBuf {
        let calls = std::fs::read_to_string(self.dir.path().join("calls")).unwrap();
        calls.lines().rev().find_map(|l| l.strip_prefix("acp  ")).unwrap().into()
    }

    fn clear_calls(&self) {
        std::fs::write(self.dir.path().join("calls"), "").unwrap();
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("calls")).unwrap()
    }
}

fn lines(db: &Path, start: &str) -> Vec<String> {
    std::fs::read_to_string(db).unwrap().lines().filter(|l| l.starts_with(start)).map(str::to_owned).collect()
}

fn turns(db: &Path) -> Vec<String> {
    lines(db, "turn ").iter().map(|l| l.splitn(3, ' ').nth(2).unwrap().to_owned()).collect()
}

#[tokio::test]
async fn a_chat_with_a_session_goes_on_with_it_in_a_database_of_its_own() {
    let mut rig = Rig::new();
    // Before chats had their own.
    let db = rig.setup.opencode_db.take();
    rig.turn("one").await;
    assert_eq!(rig.ran_on(), rig.sign_in_db());

    rig.setup.opencode_db = db;
    rig.turn("two").await;
    assert_eq!(rig.ran_on(), rig.db);
    assert_eq!(turns(&rig.db), ["one", "two"]);
    assert_eq!(lines(&rig.db, "{"), [key("cred_1", "first")]);

    // Nothing changed: the keys are only looked at.
    rig.clear_calls();
    rig.turn("three").await;
    assert_eq!(rig.calls(), format!("auth export {}\nacp  {}\n", rig.sign_in_db().display(), rig.db.display()));
    assert_eq!(turns(&rig.db), ["one", "two", "three"]);
    // The folder the commands ran in is gone, with the keys that were in it.
    let left: Vec<_> = std::fs::read_dir(rig.setup.server_dir.join("private")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, ["chat"]);
    assert!(!rig.setup.private_dir.join("opencode-next").exists());
}

#[tokio::test]
async fn keys_that_change_or_go_do_so_in_the_chats_database_which_keeps_its_session() {
    let rig = Rig::new();
    rig.sign_in(&[&key("cred_1", "first"), &key("cred_2", "other")]);
    rig.turn("one").await;
    for keys in [vec![key("cred_1", "second"), key("cred_2", "other")], vec![key("cred_2", "other")], vec![]] {
        rig.sign_in(&keys.iter().map(String::as_str).collect::<Vec<_>>());
        rig.turn("more").await;
        assert_eq!(rig.ran_on(), rig.db);
        assert_eq!(lines(&rig.db, "{"), keys, "the chat has the keys the sign-in has, and no others");
    }
    assert_eq!(turns(&rig.db), ["one", "more", "more", "more"]);
    assert_eq!(lines(&rig.db, "session ").len(), 1);
}

#[tokio::test]
async fn a_sign_in_to_an_account_is_never_copied() {
    let rig = Rig::new();
    rig.sign_in(&[&key("cred_1", "first"), &account("cred_2")]);
    rig.turn("one").await;
    assert_eq!(rig.ran_on(), rig.sign_in_db());
    assert!(!rig.calls().contains("import") && !rig.db.exists(), "{}", rig.calls());
}

#[tokio::test]
async fn a_chat_that_goes_back_to_the_sign_ins_database_does_not_take_up_the_old_copy_of_its_session() {
    let mut rig = Rig::new();
    let db = rig.setup.opencode_db.take();
    rig.turn("one").await;
    rig.setup.opencode_db = db;
    rig.turn("two").await;

    rig.sign_in(&[&key("cred_1", "first"), &account("cred_2")]);
    rig.turn("three").await;
    assert_eq!(rig.ran_on(), rig.sign_in_db());
    let said = turns(&rig.sign_in_db());
    assert!(said.len() == 2 && said[1].contains("RECAP") && said[1].contains("three"), "a new session is told the exchange: {said:?}");
    assert_eq!(lines(&rig.sign_in_db(), "session ").len(), 2);
    assert!(!rig.db.exists(), "the copy of the keys is gone");

    // Signed out again, it takes the session it has now along.
    rig.sign_in(&[&key("cred_1", "first")]);
    rig.turn("four").await;
    assert_eq!(rig.ran_on(), rig.db);
    assert_eq!(turns(&rig.db).last().unwrap(), "four");
    assert_eq!(turns(&rig.db).len(), 2);
}

#[tokio::test]
async fn a_database_that_is_gone_does_not_bring_the_old_copy_of_the_session_back() {
    let mut rig = Rig::new();
    let db = rig.setup.opencode_db.take();
    rig.turn("one").await;
    rig.setup.opencode_db = db;
    rig.turn("two").await;
    // As after a backup is restored, which leaves the database out.
    std::fs::remove_dir_all(rig.db.parent().unwrap()).unwrap();
    rig.turn("three").await;
    assert_eq!(rig.ran_on(), rig.db);
    let said = turns(&rig.db);
    assert!(said.len() == 1 && said[0].contains("RECAP"), "{said:?}");
}

#[tokio::test]
async fn a_chat_whose_database_cannot_be_made_goes_on_in_the_sign_ins() {
    for command in ["auth-export", "auth-import", "session-export", "session-import"] {
        let mut rig = Rig::new();
        let db = rig.setup.opencode_db.take();
        rig.turn("one").await;
        rig.setup.opencode_db = db;
        rig.fail(command, true);
        rig.turn("two").await;
        assert_eq!(rig.ran_on(), rig.sign_in_db(), "{command}");
        assert_eq!(turns(&rig.sign_in_db()), ["one", "two"], "{command}: with the session it had");
        assert!(!rig.db.exists() && !rig.setup.private_dir.join("opencode-next").exists(), "{command}: nothing half made stays");

        rig.fail(command, false);
        rig.turn("three").await;
        assert_eq!((rig.ran_on(), turns(&rig.db)), (rig.db.clone(), vec!["one".to_owned(), "two".into(), "three".into()]), "{command}: the next start tries again");
    }
}

#[tokio::test]
async fn keys_that_cannot_be_brought_over_do_not_leave_the_chat_on_the_old_ones() {
    let rig = Rig::new();
    rig.turn("one").await;
    rig.sign_in(&[]);
    rig.fail("auth-import", true);
    rig.turn("two").await;
    assert_eq!(rig.ran_on(), rig.sign_in_db());
    assert!(!rig.db.exists());
    assert!(turns(&rig.sign_in_db())[0].contains("RECAP"));
}

#[tokio::test]
async fn an_added_accounts_keys_are_its_own_and_not_the_sign_ins() {
    let mut rig = Rig::new();
    rig.turn("one").await;
    let folder = rig.dir.path().join("acc-1");
    std::fs::create_dir_all(&folder).unwrap();
    rig.config.account = Some(folder);
    rig.sign_in(&[&key("cred_9", "theirs")]);
    rig.turn("two").await;
    assert_eq!(rig.ran_on(), rig.db);
    assert_eq!(lines(&rig.db, "{"), [key("cred_9", "theirs")]);
    let said = turns(&rig.db);
    assert!(said.len() == 1 && said[0].contains("RECAP"), "a session stays with its account: {said:?}");
}

#[tokio::test]
async fn a_link_the_agent_leaves_among_its_files_is_not_written_through() {
    let rig = Rig::new();
    rig.turn("one").await;
    let outside = rig.setup.server_dir.join("other");
    std::fs::write(&outside, "precious").unwrap();
    // All the agent can write to is the database's folder.
    let dir = rig.db.parent().unwrap();
    for name in ["opencode.db", "ready", "credentials.sha256", "opencode-database"] {
        let _ = std::fs::remove_file(dir.join(name));
        std::os::unix::fs::symlink(&outside, dir.join(name)).unwrap();
    }
    rig.sign_in(&[&key("cred_1", "second")]);
    rig.turn("two").await;
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "precious");
    assert!(rig.ran_on() == rig.db && std::fs::symlink_metadata(&rig.db).unwrap().is_file());
}
