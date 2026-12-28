//! The `codex` driver against a script that speaks `codex app-server` the way the real one did when it was
//! recorded (notifications before a response, no `jsonrpc` field in answers, `idle` before `turn/completed`, the
//! last usage repeated when a thread is resumed). What it receives is logged in its home for the tests to read.
//! The prompt picks what a turn does: `approve` asks to run a command (`nocmd` without naming it), `slow` waits to be
//! interrupted, `boom` fails, `die` exits after spending, `renew` replaces the login link with a renewed login.
//! A `tools-fail` file in the home has a tool server fail as the thread opens.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::codex::{Codex, CodexConfig};
use engine::{ChatSetup, Decision, DecisionFuture, End, Event, Gate, McpEndpoint, PermissionGate, PermissionRequest};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

const FAKE: &str = r#"#!/bin/sh
LOG="$CODEX_HOME/fake.log"
echo "ARGS $*" >> "$LOG"
echo "KEY ${ORB_MCP_KEY:-none}" >> "$LOG"
echo "ENV $(env | grep -c .)" >> "$LOG"
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p'; }
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$LOG"
  id=$(id_of "$line")
  prof=''
  case "$line" in *'"default_permissions":"openrustbot"'*) [ -f "$CODEX_HOME/no-profiles" ] || prof=',"activePermissionProfile":{"id":"openrustbot","extends":":workspace"}' ;; esac
  case "$line" in
    *'"method":"initialize"'*)
      out '{"method":"remoteControl/status/changed","params":{"status":"disabled"}}'
      out '{"id":'$id',"result":{"userAgent":"fake","codexHome":"x"}}' ;;
    *'"method":"skills/list"'*)
      out '{"id":'$id',"result":{"data":[{"cwd":"x","skills":[{"name":"mine","path":"/home/person/.agents/skills/mine/SKILL.md","scope":"user","enabled":true},{"name":"bots","path":"/work/.agents/skills/bots/SKILL.md","scope":"repo","enabled":true},{"name":"imagegen","path":"/h/skills/.system/imagegen/SKILL.md","scope":"system","enabled":true}]}]}}' ;;
    *'"method":"skills/config/write"'*)
      out '{"id":'$id',"result":{"effectiveEnabled":false}}' ;;
    *'"method":"thread/start"'*)
      touch "$CODEX_HOME/thread-ok"
      if [ -f "$CODEX_HOME/tools-fail" ]; then
        out '{"method":"mcpServer/startupStatus/updated","params":{"threadId":null,"name":"notion","status":"failed","error":"401"}}'
      fi
      out '{"method":"thread/status/changed","params":{"threadId":"th-1","status":{"type":"idle"}}}'
      out '{"id":'$id',"result":{"thread":{"id":"th-1"},"model":"gpt-default"'$prof'}}' ;;
    *'"method":"thread/resume"'*)
      if [ -f "$CODEX_HOME/resume-fails" ]; then
        out '{"id":'$id',"error":{"code":-32600,"message":"failed to load rollout: database is locked"}}'
      elif [ -f "$CODEX_HOME/source-gone" ]; then
        out '{"id":'$id',"error":{"code":-32600,"message":"invalid paginated history lineage for th-1: missing source rollout"}}'
      elif [ -f "$CODEX_HOME/thread-empty" ]; then
        out '{"id":'$id',"error":{"code":-32603,"message":"failed to read thread: thread-store internal error: failed to read session metadata /h/sessions/th-1.jsonl: rollout at /h/sessions/th-1.jsonl is empty"}}'
      elif [ -f "$CODEX_HOME/thread-ok" ] && case "$line" in *'"threadId":"th-1"'*) true;; *) false;; esac; then
        out '{"id":'$id',"result":{"thread":{"id":"th-1"},"model":"gpt-default"'$prof'}}'
      else
        out '{"id":'$id',"error":{"code":-32600,"message":"no rollout found for thread id"}}'
      fi ;;
    *'"method":"thread/compact/start"'*)
      out '{"id":'$id',"result":{}}'
      out '{"method":"turn/started","params":{"threadId":"th-1","turn":{"id":"tu-c","status":"inProgress","items":[]}}}'
      if [ -f "$CODEX_HOME/long-summary" ]; then
        IFS= read -r more
        printf '%s\n' "$more" >> "$LOG"
        case "$more" in *'"method":"turn/interrupt"'*'"turnId":"tu-c"'*) ;; *) exit 4 ;; esac
        out '{"id":'$(id_of "$more")',"result":{}}'
        out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-c","status":"interrupted","items":[]}}}'
        continue
      fi
      out '{"method":"item/completed","params":{"threadId":"th-1","turnId":"tu-c","item":{"type":"contextCompaction","id":"k1"}}}'
      out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-1","turnId":"tu-c","tokenUsage":{"total":{"inputTokens":201000,"cachedInputTokens":600,"cacheWriteInputTokens":0,"outputTokens":905,"totalTokens":0},"last":{"totalTokens":4000},"modelContextWindow":258400}}}'
      out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-c","status":"completed","items":[]}}}' ;;
    *'"method":"turn/start"'*'"type":"localAudio"'*)
      if [ -f "$CODEX_HOME/no-sound" ]; then
        out '{"id":'$id',"error":{"code":-32600,"message":"Invalid request: unknown variant `localAudio`, expected one of `text`, `image`, `localImage`, `skill`, `mention`"}}'
      else
        out '{"id":'$id',"result":{"turn":{"id":"tu-s","status":"inProgress","items":[]}}}'
        out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"tu-s","status":"completed","items":[]}}}'
      fi ;;
    *'"method":"turn/start"'*)
      n=$(cat "$CODEX_HOME/n" 2>/dev/null || echo 0); n=$((n+1)); echo $n > "$CODEX_HOME/n"
      t="tu-$n"
      if [ $n -gt 1 ]; then
        p=$((n-1))
        out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-1","turnId":"tu-'$p'","tokenUsage":{"total":{"inputTokens":'$((p*1000))',"cachedInputTokens":'$((p*600))',"cacheWriteInputTokens":0,"outputTokens":'$((p*5))',"reasoningOutputTokens":0,"totalTokens":0}}}}'
      fi
      out '{"id":'$id',"result":{"turn":{"id":"'$t'","status":"inProgress","items":[]}}}'
      out '{"method":"turn/started","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"inProgress","items":[]}}}'
      case "$line" in
        *renew*)
          rm -f "$CODEX_HOME/auth.json"
          printf '%s' '{"tokens":"renewed"}' > "$CODEX_HOME/auth.json"
          touch -t 203701010000 "$CODEX_HOME/auth.json" ;;
      esac
      case "$line" in
        *fills*)
          out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-1","turnId":"'$t'","tokenUsage":{"total":{"inputTokens":1000,"cachedInputTokens":600,"cacheWriteInputTokens":0,"outputTokens":5,"totalTokens":0},"last":{"totalTokens":200000},"modelContextWindow":258400}}}'
          out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"completed","items":[]}}}' ;;
        *die*)
          out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-1","turnId":"'$t'","tokenUsage":{"total":{"inputTokens":'$((n*1000))',"cachedInputTokens":'$((n*600))',"cacheWriteInputTokens":0,"outputTokens":'$((n*5))',"reasoningOutputTokens":0,"totalTokens":0}}}}'
          exit 3 ;;
        *redo*)
          out '{"method":"item/started","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"agentMessage","id":"m1","text":""}}}'
          out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"'$t'","itemId":"m1","delta":"The ans"}}'
          out '{"method":"error","params":{"threadId":"th-1","turnId":"'$t'","willRetry":true,"error":{"message":"stream disconnected"}}}'
          out '{"method":"item/started","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"agentMessage","id":"m2","text":""}}}'
          out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"'$t'","itemId":"m2","delta":"The answer."}}'
          out '{"method":"item/completed","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"agentMessage","id":"m2","text":"The answer."}}}'
          out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"completed","items":[]}}}' ;;
        *boom*)
          out '{"method":"error","params":{"threadId":"th-1","turnId":"'$t'","willRetry":false,"error":{"message":"usage limit reached"}}}'
          out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"failed","items":[],"error":{"message":"usage limit reached","additionalDetails":"try later"}}}}' ;;
        *slow*)
          out '{"method":"item/started","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"agentMessage","id":"m1","text":""}}}'
          out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"'$t'","itemId":"m1","delta":"working"}}'
          case "$line" in *command*)
            out '{"method":"item/completed","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"agentMessage","id":"m1","text":"working"}}}'
            for c in 'th-1","turnId":"'$t'|c1|11|started' 'th-1","turnId":"'$t'|c2|12|started' 'th-sub","turnId":"tu-sub|c3|13|started' 'th-1","turnId":"'$t'|c2|12|completed'; do
              out "$(printf '%s' "$c" | sed 's/^\(.*\)|\(.*\)|\(.*\)|\(.*\)$/{"method":"item\/\4","params":{"threadId":"\1","item":{"type":"commandExecution","id":"\2","processId":"\3","command":"sleep 60","status":"inProgress"}}}/')"
            done ;;
          esac
          while IFS= read -r more; do
            printf '%s\n' "$more" >> "$LOG"
            case "$more" in
              *'"method":"turn/interrupt"'*)
                out '{"id":'$(id_of "$more")',"result":{}}'
                out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"interrupted","items":[]}}}'
                break ;;
            esac
          done ;;
        *approve*)
          cmd="rm -rf build"
          case "$line" in *wipe*) cmd="rm -rf /" ;; *secret*) cmd="cat /srv/orb-data/secret-key" ;; esac
          out '{"method":"item/started","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"commandExecution","id":"c1","command":"'"$cmd"'","status":"inProgress"}}}'
          named=',"command":"'"$cmd"'"'
          case "$line" in *nocmd*) named="" ;; esac
          out '{"id":900,"method":"item/commandExecution/requestApproval","params":{"threadId":"th-1","turnId":"'$t'","itemId":"c1"'"$named"'}}'
          IFS= read -r answer
          printf '%s\n' "$answer" >> "$LOG"
          case "$answer" in *'"decision":"decline"'*) said=declined ;; *'"decision":"accept"'*) said=accepted ;; *) said=other ;; esac
          out '{"method":"item/completed","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"commandExecution","id":"c1","command":"'"$cmd"'","status":"declined"}}}'
          out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"'$t'","itemId":"m1","delta":"'$said'"}}'
          out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"completed","items":[]}}}' ;;
        *)
          out '{"method":"item/started","params":{"threadId":"th-1","turnId":"'$t'","item":{"type":"agentMessage","id":"m1","text":""}}}'
          out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"'$t'","itemId":"m1","delta":"o"}}'
          out '{"method":"item/agentMessage/delta","params":{"threadId":"th-1","turnId":"'$t'","itemId":"m1","delta":"k"}}'
          out '{"method":"thread/tokenUsage/updated","params":{"threadId":"th-1","turnId":"'$t'","tokenUsage":{"total":{"inputTokens":'$((n*1000))',"cachedInputTokens":'$((n*600))',"cacheWriteInputTokens":0,"outputTokens":'$((n*5))',"reasoningOutputTokens":0,"totalTokens":0}}}}'
          out '{"method":"thread/status/changed","params":{"threadId":"th-1","status":{"type":"idle"}}}'
          out '{"method":"turn/completed","params":{"threadId":"th-1","turn":{"id":"'$t'","status":"completed","items":[]}}}' ;;
      esac ;;
  esac
done
"#;

struct Rig {
    dir: tempfile::TempDir,
    config: CodexConfig,
    setup: ChatSetup,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("codex");
    std::fs::write(&bin, FAKE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let login = dir.path().join("login");
    std::fs::create_dir_all(&login).unwrap();
    std::fs::write(login.join("auth.json"), r#"{"tokens":"login"}"#).unwrap();
    let config = CodexConfig { bin, login_home: Some(login), transcript: None, own_sandbox: true, hidden: vec![] };
    let setup = ChatSetup {
        workdir: dir.path().join("work"),
        private_dir: dir.path().join("private"),
        session_id: "session-1".into(),
        model: Some("gpt-x".into()),
        effort: Some("low".into()),
        instructions: Some("You are a test bot.".into()),
        mcp: Some(McpEndpoint { url: "http://127.0.0.1:1/mcp".into(), key: "the-secret-key".into(), connections: vec!["notion".into()] }),
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    Rig { dir, config, setup }
}

impl Rig {
    fn driver(&self) -> Codex {
        Codex::new(self.config.clone(), self.setup.clone())
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.setup.private_dir.join("codex-home/fake.log")).unwrap_or_default()
    }
}

/// Everything the turn reports until it ends.
async fn turn(codex: &mut Codex, text: &str) -> Vec<Event> {
    codex.start_turn(text).await.unwrap();
    let mut events = vec![];
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("turn ends").unwrap();
        let ended = matches!(event, Event::Ended(_));
        events.push(event);
        if ended {
            return events;
        }
    }
}

fn said(events: &[Event]) -> String {
    events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect()
}

fn usage(events: &[Event]) -> (u64, u64, u64, u64) {
    let u = events.iter().find_map(|e| if let Event::Usage(u) = e { Some(u) } else { None }).expect("usage");
    let m = &u.models[0];
    (m.input_tokens, m.output_tokens, m.cache_read_tokens, m.cache_write_tokens)
}

#[tokio::test]
async fn a_turn_streams_text_and_usage_and_the_thread_is_resumed_by_the_next_process() {
    let rig = rig();
    let mut codex = rig.driver();
    let events = turn(&mut codex, "hello").await;
    assert_eq!(said(&events), "ok");
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    // Cached input is taken out of the input, so the four counts do not overlap.
    assert_eq!(usage(&events), (400, 5, 600, 0));
    // The model the bot was given is the one reported.
    let Some(Event::Usage(u)) = events.iter().find(|e| matches!(e, Event::Usage(_))) else { unreachable!() };
    assert_eq!(u.models[0].model, "gpt-x");

    let log = rig.log();
    assert!(log.contains("ARGS app-server"), "{log}");
    // The key is in the process's environment and nowhere on the wire or in a file.
    assert!(log.contains("KEY the-secret-key"), "{log}");
    let wire: String = log.lines().filter(|l| l.starts_with('{')).collect::<Vec<_>>().join("\n");
    assert!(!wire.contains("the-secret-key"), "{wire}");
    assert!(wire.contains(r#""bearer_token_env_var":"ORB_MCP_KEY""#) && wire.contains(r#""tool_timeout_sec":660"#), "{wire}");
    assert!(wire.contains(r#""default_tools_approval_mode":"approve""#) && wire.contains("http://127.0.0.1:1/mcp/c/notion"), "{wire}");
    assert!(wire.contains(r#""developerInstructions":"You are a test bot.""#) && wire.contains(r#""model":"gpt-x""#), "{wire}");
    assert!(wire.contains(r#""approvalPolicy":"never""#) && wire.contains(r#""sandbox":"workspace-write""#), "{wire}");
    assert!(wire.contains(r#""effort":"low""#), "{wire}");
    assert!(wire.contains(r#""features.goals":false"#), "Codex starts no turns of its own: {wire}");
    // Only the person's own skills are switched off, not the bot's.
    assert!(wire.contains("/home/person/.agents/skills/mine/SKILL.md") && !wire.contains("bots/SKILL.md"), "{wire}");
    // Nothing of the server's secrets or the person's environment reaches it.
    let home = rig.setup.private_dir.join("codex-home");
    assert!(std::fs::read_to_string(home.join("config.toml")).unwrap().contains("exclude = [\"ORB_*\"]"));
    assert_eq!(std::fs::read_to_string(home.join("AGENTS.md")).unwrap(), "");
    let link = std::fs::read_link(home.join("auth.json")).unwrap();
    assert_eq!(link, rig.config.login_home.clone().unwrap().join("auth.json"));
    let kept = std::fs::read_to_string(rig.setup.private_dir.join("codex-thread")).unwrap();
    assert_eq!(kept.trim(), "session-1 th-1");

    // A second turn in the same process costs its own tokens.
    let events = turn(&mut codex, "again").await;
    assert_eq!(usage(&events), (400, 5, 600, 0));
    codex.close().await;
    assert!(!codex.is_open());

    // A new process resumes the thread. Codex repeats the last usage under the earlier turn's id first; the turn
    // is not charged with the thread's past.
    let mut codex = rig.driver();
    let events = turn(&mut codex, "third").await;
    assert_eq!(usage(&events), (400, 5, 600, 0));
    let log = rig.log();
    let resume = log.lines().find(|l| l.contains("thread/resume")).expect("a resume");
    assert!(resume.contains(r#""threadId":"th-1""#) && resume.contains(r#""excludeTurns":true"#), "{resume}");
    assert_eq!(log.matches("thread/start").count(), 1, "{log}");
    // The skills were switched off again for the new process, and the thread's instructions given again.
    assert_eq!(log.matches("skills/config/write").count(), 2, "{log}");
    assert!(resume.contains("developerInstructions"), "{resume}");
    codex.close().await;
}

#[tokio::test]
async fn what_codex_asks_to_do_outside_its_sandbox_is_refused_and_the_turn_goes_on() {
    let rig = rig();
    let mut codex = rig.driver();
    let events = turn(&mut codex, "approve please").await;
    assert_eq!(said(&events), "declined");
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    assert!(events.contains(&Event::ToolStarted { id: "c1".into(), name: "bash".into() }));
    assert!(events.contains(&Event::ToolEnded { id: "c1".into(), failed: true }));
    let answer = rig.log().lines().find(|l| l.contains(r#""id":900"#)).expect("the request was answered").to_owned();
    assert!(answer.contains(r#""decision":"decline""#), "{answer}");
    codex.close().await;
}

#[tokio::test]
async fn a_running_turn_is_interrupted_and_a_stop_while_starting_ends_it_too() {
    let rig = rig();
    let mut codex = rig.driver();
    codex.start_turn("slow please").await.unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("text comes").unwrap();
        if event == Event::Text("working".into()) {
            break;
        }
    }
    codex.stop().await.unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("turn ends").unwrap();
        if let Event::Ended(end) = event {
            assert_eq!(end, End::Stopped);
            break;
        }
    }
    let log = rig.log();
    let interrupt = log.lines().find(|l| l.contains("turn/interrupt")).expect("an interrupt was sent");
    assert!(interrupt.contains(r#""threadId":"th-1""#) && interrupt.contains(r#""turnId":"tu-1""#), "{interrupt}");
    // The process is still there for the next turn.
    assert!(codex.is_open());
    codex.close().await;

    let mut codex = rig.driver();
    codex.start_turn("slow please").await.unwrap();
    codex.stop().await.unwrap();
    let event = tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("ends").unwrap();
    assert_eq!(event, Event::Ended(End::Stopped));
    assert!(!codex.is_open());
}

#[tokio::test]
async fn a_thread_that_is_gone_is_started_again_and_failures_are_told() {
    let rig = rig();
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    codex.close().await;
    // Codex's files of the thread are gone.
    std::fs::remove_file(rig.setup.private_dir.join("codex-home/thread-ok")).unwrap();
    let mut codex = rig.driver();
    let events = turn(&mut codex, "hello").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    assert_eq!(rig.log().matches("thread/start").count(), 2);

    let events = turn(&mut codex, "boom").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Failed("usage limit reached: try later".into()))));

    // A process that ends in the middle of a turn fails the turn, and the next one starts it again.
    let events = turn(&mut codex, "die").await;
    assert!(matches!(events.last(), Some(Event::Ended(End::Failed(why))) if why.contains("stopped unexpectedly")), "{events:?}");
    // What it spent before it ended is counted all the same.
    assert_eq!(usage(&events), (400, 5, 600, 0));
    let events = turn(&mut codex, "hello").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    codex.close().await;
}

/// A thread whose earlier part is gone can never be opened again: a new one takes its place and is told the chat.
#[tokio::test]
async fn a_thread_whose_earlier_part_is_gone_is_replaced_by_one_told_the_chat() {
    replaced_by_one_told_the_chat("source-gone").await;
}

/// Nor can one whose file is empty: every later turn of the chat would fail on it.
#[tokio::test]
async fn a_thread_whose_file_is_empty_is_replaced_by_one_told_the_chat() {
    replaced_by_one_told_the_chat("thread-empty").await;
}

/// Resuming the thread fails the way the file `why` in Codex's folder makes the stand-in fail.
async fn replaced_by_one_told_the_chat(why: &str) {
    let rig = rig();
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    codex.close().await;
    std::fs::write(rig.setup.private_dir.join("codex-home").join(why), "").unwrap();
    let mut codex = rig.driver();
    codex.set_recap(Some("Person: my cat is Mavi".into()));
    let events = turn(&mut codex, "and now?").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)), "{events:?}");
    let log = rig.log();
    assert_eq!(log.matches("thread/start").count(), 2);
    assert!(log.lines().any(|l| l.contains("turn/start") && l.contains("my cat is Mavi") && l.contains("and now?")), "{log}");
    codex.close().await;
}

#[tokio::test]
async fn a_message_lost_in_the_middle_is_taken_back_before_it_comes_anew() {
    let rig = rig();
    let mut codex = rig.driver();
    let events = turn(&mut codex, "redo").await;
    let words: Vec<&Event> = events.iter().filter(|e| matches!(e, Event::Text(_) | Event::TakenBack(_))).collect();
    assert_eq!(words, [&Event::Text("The ans".into()), &Event::TakenBack("The ans".into()), &Event::Text("The answer.".into())]);
    codex.close().await;
}

/// A thread Codex could not open for another reason than its being gone is kept: the turn fails, and the next one
/// goes on in the same thread rather than in a new one that knows nothing of the chat.
#[tokio::test]
async fn a_thread_codex_cannot_open_for_now_is_kept_for_the_next_turn() {
    let rig = rig();
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    codex.close().await;
    let fails = rig.setup.private_dir.join("codex-home/resume-fails");
    std::fs::write(&fails, "").unwrap();
    let mut codex = rig.driver();
    let events = turn(&mut codex, "hello").await;
    assert!(matches!(events.last(), Some(Event::Ended(End::Failed(why))) if why.contains("database is locked")), "{events:?}");
    assert!(rig.setup.private_dir.join("codex-thread").exists(), "the thread is kept");
    std::fs::remove_file(&fails).unwrap();
    let events = turn(&mut codex, "hello").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    assert_eq!(rig.log().matches("thread/start").count(), 1, "no new thread was started");
    codex.close().await;
}

#[tokio::test]
async fn without_a_login_the_turn_says_so_and_nothing_is_started() {
    let rig = rig();
    std::fs::remove_file(rig.config.login_home.clone().unwrap().join("auth.json")).unwrap();
    let mut codex = rig.driver();
    let why = codex.start_turn("hello").await.unwrap_err().to_string();
    assert!(why.contains("not signed in") && why.contains("Settings > Subscriptions"), "{why}");
    assert!(!codex.is_open());
}

#[tokio::test]
async fn a_login_codex_renewed_in_the_bots_home_is_moved_back_before_the_link_is_made_again() {
    let rig = rig();
    let home = rig.setup.private_dir.join("codex-home");
    std::fs::create_dir_all(&home).unwrap();
    // Codex replaced the link with its own file when it renewed the token.
    std::fs::write(home.join("auth.json"), r#"{"tokens":"renewed"}"#).unwrap();
    // Written a moment after the login, it can carry the same time to the file system's precision; it is renewed
    // later than that, and only a newer file is taken for the login.
    let login_written = std::fs::metadata(rig.config.login_home.as_ref().unwrap().join("auth.json")).unwrap().modified().unwrap();
    let renewed = std::fs::File::options().write(true).open(home.join("auth.json")).unwrap();
    renewed.set_modified(login_written + Duration::from_secs(60)).unwrap();
    drop(renewed);
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    codex.close().await;
    let login = rig.config.login_home.clone().unwrap().join("auth.json");
    assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed"}"#);
    assert!(std::fs::symlink_metadata(home.join("auth.json")).unwrap().file_type().is_symlink());
    assert!(Path::new(&login).exists());
    drop(rig.dir);
}

/// A gate that answers what it was told to and keeps what it was asked.
struct Answers {
    decision: Decision,
    asked: std::sync::Mutex<Vec<PermissionRequest>>,
}

impl PermissionGate for Answers {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        self.asked.lock().unwrap().push(request);
        let decision = self.decision.clone();
        Box::pin(async move {
            // Later than the line is read, as a person's answer is.
            tokio::time::sleep(Duration::from_millis(150)).await;
            decision
        })
    }
}

#[tokio::test]
async fn with_a_gate_codex_asks_and_what_the_gate_decides_is_answered() {
    for (decision, want, wire) in [(Decision::Allow, "accepted", "accept"), (Decision::Deny("no".into()), "declined", "decline")] {
        let mut rig = rig();
        let gate = std::sync::Arc::new(Answers { decision, asked: Default::default() });
        rig.setup.permissions = Some(Gate(gate.clone()));
        let mut codex = rig.driver();
        let events = turn(&mut codex, "approve please").await;
        assert_eq!(said(&events), want);
        let asked = gate.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 1);
        assert_eq!((asked[0].tool.as_str(), asked[0].command.as_deref()), ("Bash", Some("rm -rf build")));
        let answer = rig.log().lines().find(|l| l.contains(r#""id":900"#)).expect("the request was answered").to_owned();
        assert!(answer.contains(&format!(r#""decision":"{wire}""#)), "{answer}");
        // Codex is told to ask about everything that is not known to be harmless, and to ask for the person's
        // connections' tools, not the server's own.
        let started = rig.log().lines().find(|l| l.contains(r#""method":"thread/start""#)).expect("thread started").to_owned();
        assert!(started.contains(r#""approvalPolicy":"untrusted""#), "{started}");
        assert!(started.contains(r#""default_tools_approval_mode":"prompt""#) && started.contains(r#""default_tools_approval_mode":"approve""#), "{started}");
        codex.close().await;
    }
}

#[tokio::test]
async fn without_a_gate_codex_keeps_its_policy_of_never_asking() {
    let rig = rig();
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    let started = rig.log().lines().find(|l| l.contains(r#""method":"thread/start""#)).expect("thread started").to_owned();
    assert!(started.contains(r#""approvalPolicy":"never""#) && !started.contains("prompt"), "{started}");
    codex.close().await;
}

#[tokio::test]
async fn where_something_else_is_the_sandbox_a_turn_says_so_and_a_looking_bot_is_asked_before_commands() {
    let mut rig = rig();
    let turn_line = |rig: &Rig| rig.log().lines().find(|l| l.contains(r#""method":"turn/start""#)).expect("turn started").to_owned();
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    assert!(!turn_line(&rig).contains("sandboxPolicy"), "Codex's own sandbox by default");
    codex.close().await;

    rig.config.own_sandbox = false;
    let _ = std::fs::remove_file(rig.setup.private_dir.join("codex-home/fake.log"));
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    let line = turn_line(&rig);
    // A bot with full access is asked about too, so a command never run can be refused.
    assert!(line.contains(r#""sandboxPolicy":{"type":"externalSandbox","networkAccess":"enabled"}"#) && line.contains(r#""approvalPolicy":"untrusted""#), "{line}");
    codex.close().await;

    rig.setup.read_only = true;
    let _ = std::fs::remove_file(rig.setup.private_dir.join("codex-home/fake.log"));
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    assert!(turn_line(&rig).contains(r#""approvalPolicy":"untrusted""#), "{}", turn_line(&rig));
    codex.close().await;
}

#[tokio::test]
async fn a_looking_bot_without_codexs_own_sandbox_never_lets_a_person_allow_a_command() {
    let mut rig = rig();
    let gate = std::sync::Arc::new(Answers { decision: Decision::Allow, asked: Default::default() });
    rig.setup.permissions = Some(Gate(gate.clone()));
    (rig.setup.read_only, rig.config.own_sandbox) = (true, false);
    let mut codex = rig.driver();
    let events = turn(&mut codex, "approve please").await;
    assert_eq!(said(&events), "declined");
    assert!(gate.asked.lock().unwrap().is_empty(), "the gate was not asked");
    codex.close().await;
}

#[tokio::test]
async fn with_only_the_container_around_it_a_bots_commands_run_unasked_but_one_never_run_is_refused() {
    let mut rig = rig();
    rig.config.own_sandbox = false;
    let mut codex = rig.driver();
    let events = turn(&mut codex, "approve please").await;
    assert_eq!(said(&events), "accepted");
    codex.close().await;

    let _ = std::fs::remove_file(rig.setup.private_dir.join("codex-home/fake.log"));
    let mut codex = rig.driver();
    let events = turn(&mut codex, "approve please, wipe it").await;
    assert_eq!(said(&events), "declined");
    codex.close().await;
}

#[tokio::test]
async fn a_chat_that_reaches_the_whole_computer_runs_without_a_sandbox_and_its_commands_are_not_judged_by_the_paths_they_name() {
    let mut rig = rig();
    (rig.setup.whole_computer, rig.setup.server_dir) = (true, "/srv/orb-data".into());
    let mut codex = rig.driver();
    let events = turn(&mut codex, "approve please").await;
    assert_eq!(said(&events), "accepted");
    let log = rig.log();
    let started = log.lines().find(|l| l.contains(r#""method":"thread/start""#)).expect("thread started").to_owned();
    assert!(started.contains(r#""sandbox":"danger-full-access""#), "{started}");
    let line = log.lines().find(|l| l.contains(r#""method":"turn/start""#)).expect("turn started").to_owned();
    assert!(line.contains(r#""sandboxPolicy":{"type":"dangerFullAccess"}"#) && line.contains(r#""approvalPolicy":"untrusted""#), "{line}");
    codex.close().await;

    for (words, answer) in [("approve please, wipe it", "declined"), ("approve please, read the secret", "accepted")] {
        let _ = std::fs::remove_file(rig.setup.private_dir.join("codex-home/fake.log"));
        let mut codex = rig.driver();
        let events = turn(&mut codex, words).await;
        assert_eq!(said(&events), answer, "{words}");
        codex.close().await;
    }
}

#[tokio::test]
async fn a_command_codex_does_not_name_is_not_let_through_unchecked() {
    let mut rig = rig();
    rig.config.own_sandbox = false;
    let mut codex = rig.driver();
    let events = turn(&mut codex, "approve please, nocmd").await;
    assert_eq!(said(&events), "declined");
    codex.close().await;
}

#[tokio::test]
async fn a_person_is_not_asked_about_a_command_the_card_cannot_show_or_one_never_run() {
    for (words, whole) in [("approve please, nocmd", true), ("approve please, wipe it", true), ("approve please, wipe it", false)] {
        let mut rig = rig();
        let gate = std::sync::Arc::new(Answers { decision: Decision::Allow, asked: Default::default() });
        rig.setup.permissions = Some(Gate(gate.clone()));
        rig.setup.whole_computer = whole;
        let mut codex = rig.driver();
        let events = turn(&mut codex, words).await;
        assert_eq!(said(&events), "declined", "{words}");
        assert!(gate.asked.lock().unwrap().is_empty(), "{words}: the gate was not asked");
        codex.close().await;
    }
}

#[tokio::test]
async fn a_folder_kept_as_it_is_is_only_read_in_codexs_own_sandbox() {
    let mut rig = rig();
    let (docs, shared) = (rig.setup.workdir.join("docs"), rig.dir.path().join("shared"));
    (rig.setup.locked_dirs, rig.setup.extra_dirs) = (vec![docs.clone()], vec![shared.clone()]);
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    let started = rig.log().lines().find(|l| l.contains(r#""method":"thread/start""#)).expect("thread started").to_owned();
    // A sandbox named by the thread would replace the profile.
    assert!(!started.contains(r#""sandbox":"#) && started.contains(r#""default_permissions":"openrustbot""#), "{started}");
    assert!(started.contains(r#""extends":":workspace""#) && started.contains(r#""network":{"enabled":true}"#), "{started}");
    assert!(started.contains(&format!(r#""{}":"read""#, docs.display())) && started.contains(&format!(r#""{}":"write""#, shared.display())), "{started}");
    codex.close().await;

    // A Codex that does not report the profile as the thread's would let the bot write in the folder: not used.
    let mut old = self::rig();
    old.setup.locked_dirs = vec![old.setup.workdir.join("docs")];
    let home = old.setup.private_dir.join("codex-home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("no-profiles"), "").unwrap();
    let mut codex = old.driver();
    let events = turn(&mut codex, "hello").await;
    assert!(matches!(events.last(), Some(Event::Ended(End::Failed(why))) if why.contains("update Codex")), "{events:?}");
    assert_eq!(old.log().matches("turn/start").count(), 0, "no turn ran");
}

#[tokio::test]
async fn a_tool_server_that_fails_as_the_thread_opens_is_told_with_the_first_turn() {
    let rig = rig();
    let home = rig.setup.private_dir.join("codex-home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("tools-fail"), "").unwrap();
    let mut codex = rig.driver();
    let events = turn(&mut codex, "hello").await;
    assert!(events.contains(&Event::Notice(engine::Notice::ToolsFailed(vec!["notion".into()]))), "{events:?}");
    codex.close().await;
}

#[tokio::test]
async fn a_login_codex_renews_while_it_runs_goes_back_as_its_process_ends() {
    let rig = rig();
    let mut codex = rig.driver();
    turn(&mut codex, "renew").await;
    codex.close().await;
    // The other chats read the renewed login now, not only once this chat starts again.
    let login = rig.config.login_home.clone().unwrap().join("auth.json");
    assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed"}"#);
}

#[tokio::test]
async fn a_login_renewed_for_a_question_nobody_waits_for_any_more_goes_back() {
    let rig = rig();
    let scratch = rig.dir.path().join("aside");
    let renewed = async {
        let auth = scratch.join("codex-home/auth.json");
        while !std::fs::read_to_string(&auth).is_ok_and(|t| t.contains("renewed")) || std::fs::metadata(&auth).unwrap().modified().unwrap() <= std::time::SystemTime::now() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        _ = engine::codex::complete(&rig.config, &scratch, None, None, "Answer.", "renew, slow", Duration::from_secs(20)) => panic!("it is still answering"),
        () = renewed => {}
    }
    std::fs::remove_dir_all(&scratch).unwrap();
    let login = rig.config.login_home.clone().unwrap().join("auth.json");
    assert_eq!(std::fs::read_to_string(&login).unwrap(), r#"{"tokens":"renewed"}"#);
}

#[tokio::test]
async fn a_stopped_turn_ends_the_commands_it_left_running() {
    let rig = rig();
    let mut codex = rig.driver();
    codex.start_turn("slow command please").await.unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("the command starts").unwrap();
        if matches!(&event, Event::ToolEnded { id, .. } if id == "c2") {
            break;
        }
    }
    codex.stop().await.unwrap();
    while !matches!(tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("turn ends").unwrap(), Event::Ended(_)) {}
    // A next turn is answered after what was sent before it, so the log holds it all by then.
    codex.start_turn("hi").await.unwrap();
    while !matches!(tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("turn ends").unwrap(), Event::Ended(_)) {}
    let log = rig.log();
    let mut ended: Vec<&str> = log.lines().filter(|l| l.contains("backgroundTerminals/terminate")).collect();
    ended.sort_by_key(|l| l.contains("th-sub"));
    assert_eq!(ended.len(), 2, "{ended:?}");
    assert!(ended[0].contains(r#""processId":"11""#) && ended[0].contains(r#""threadId":"th-1""#), "{ended:?}");
    assert!(ended[1].contains(r#""processId":"13""#), "a sub-agent's command ends too: {ended:?}");
    codex.close().await;
}

#[tokio::test]
async fn a_thread_that_fills_its_window_is_told_and_summed_up_in_a_turn_of_its_own() {
    let rig = rig();
    let mut codex = rig.driver();
    assert!(!codex.sum_up().unwrap(), "no process has the thread open");
    turn(&mut codex, "hello").await;
    assert_eq!(codex.held(), None, "a window not told is not guessed");
    turn(&mut codex, "fills").await;
    assert_eq!(codex.held(), Some(engine::Held::Of { tokens: 200_000, window: 258_400 }));
    assert!(codex.sum_up().unwrap());
    let mut events = vec![];
    while !matches!(events.last(), Some(Event::Ended(_))) {
        events.push(tokio::time::timeout(Duration::from_secs(20), codex.next_event()).await.expect("it ends").unwrap());
    }
    assert!(events.contains(&Event::Notice(engine::Notice::Compacted)) && events.contains(&Event::Ended(End::Done)), "{events:?}");
    assert_eq!(usage(&events), (200_000, 900, 0, 0), "only what the summing up used");
    assert_eq!(codex.held().map(engine::Held::tokens), Some(4_000));
    // The thread goes on in the same process.
    assert_eq!(said(&turn(&mut codex, "again").await), "ok");
    codex.close().await;
    assert_eq!(codex.held(), None);
}

#[tokio::test]
async fn a_summary_that_gives_way_leaves_the_process_and_what_runs_in_it() {
    let rig = rig();
    let mut codex = rig.driver();
    turn(&mut codex, "fills").await;
    std::fs::write(rig.setup.private_dir.join("codex-home/long-summary"), "").unwrap();
    assert!(codex.sum_up().unwrap());
    // As it goes on: Codex has told the turn.
    let _ = tokio::time::timeout(Duration::from_millis(300), codex.next_event()).await;
    codex.leave_summary().await;
    assert_eq!(said(&turn(&mut codex, "now change the title").await), "ok");
    assert_eq!(rig.log().matches("\"method\":\"initialize\"").count(), 1, "the same process answers");
    codex.close().await;
}

#[tokio::test]
async fn a_codex_that_knows_no_sound_gets_the_turn_without_it() {
    let rig = rig();
    std::fs::create_dir_all(&rig.setup.workdir).unwrap();
    std::fs::write(rig.setup.workdir.join("voice-7.ogg"), b"OggS\0\x02").unwrap();
    let mut codex = rig.driver();
    turn(&mut codex, "hello").await;
    std::fs::write(rig.setup.private_dir.join("codex-home/no-sound"), "").unwrap();
    let text = "Files sent with this message, in your working folder:\n- voice-7.ogg (audio/ogg, 6 bytes)";
    for _ in 0..2 {
        let events = turn(&mut codex, text).await;
        assert_eq!((said(&events).as_str(), events.last()), ("ok", Some(&Event::Ended(End::Done))));
    }
    let log = rig.log();
    let sounds = log.lines().filter(|l| l.contains("turn/start") && l.contains("localAudio")).count();
    assert_eq!(sounds, 1, "it is not tried again");
    codex.close().await;
}

#[tokio::test]
async fn a_voice_note_is_given_as_sound_beside_the_words() {
    let rig = rig();
    let note = rig.setup.workdir.join("attachments/p/1/voice-7.ogg");
    std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    std::fs::write(&note, b"OggS\0\x02").unwrap();
    let mut codex = rig.driver();
    let text = "🎤 bring milk\n\nFiles sent with this message, in your working folder:\n- attachments/p/1/voice-7.ogg (audio/ogg, 6 bytes)";
    turn(&mut codex, text).await;
    let log = rig.log();
    let sent: serde_json::Value = serde_json::from_str(log.lines().find(|l| l.contains("turn/start")).unwrap()).unwrap();
    let input = &sent["params"]["input"];
    assert!(input[0]["text"].as_str().unwrap().contains("bring milk"), "{input}");
    assert_eq!(input[1], serde_json::json!({ "type": "localAudio", "path": note }));
    codex.close().await;
}

/// One question outside any chat: its words go to a thread that can only answer, and what it cost is told.
#[tokio::test]
async fn a_question_beside_the_chats_is_answered_and_a_step_instead_ends_it() {
    let rig = rig();
    let ask = async |name: &str, words: &str, wait: u64| {
        let scratch = rig.dir.path().join(name);
        let answer = engine::codex::complete(&rig.config, &scratch, Some("gpt-small"), Some("low"), "Answer in JSON.", words, Duration::from_millis(wait)).await;
        (answer, std::fs::read_to_string(scratch.join("codex-home/fake.log")).unwrap_or_default())
    };
    let (answer, log) = ask("a", "redo this", 20_000).await;
    let answer = answer.unwrap();
    assert_eq!((answer.text.as_str(), answer.usage.models[0].model.as_str()), ("The answer.", "gpt-default"), "the whole message, not one that was taken back");
    let sent = |what: &str| assert!(log.contains(what), "{what} in {log}");
    for what in [r#""experimentalApi":true"#, r#""environments":[]"#, r#""ephemeral":true"#, r#""baseInstructions":"Answer in JSON.""#, r#""features.shell_tool":false"#, r#""model":"gpt-small""#, r#""effort":"low""#] {
        sent(what);
    }
    assert!(log.contains("KEY none"), "no tool server is reached");

    let (answer, log) = ask("b", "approve", 20_000).await;
    assert!(answer.unwrap_err().to_string().contains("commandExecution"), "{log}");
    let (answer, _) = ask("c", "boom", 20_000).await;
    assert!(answer.unwrap_err().to_string().contains("usage limit reached"));
    let (answer, _) = ask("d", "slow", 700).await;
    assert!(answer.unwrap_err().to_string().contains("in time"));
}
