//! The generic ACP agent driver against a script that speaks the protocol the way OpenCode does (its options for
//! model and thinking level, `session/resume`). Switches written at the top of the script choose what it can do:
//! `LOAD`, `RESUME` (which ways it opens a session again), `HTTP` (whether it takes HTTP MCP servers) and
//! `LOGIN` (whether it says its login is missing). The prompt picks what a turn does: `perm-in` and `perm-out` ask
//! permission for a file inside and outside the folder, `echo` says back what it was sent, `slow` waits to be
//! cancelled, `stubborn` ignores the cancel, `login` answers that its login is missing. What it receives is
//! logged next to it for the tests to read.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::agents::{self, Agent, AgentsConfig};
use engine::{ChatSetup, Decision, DecisionFuture, End, Event, Gate, McpEndpoint, PermissionGate, PermissionRequest};
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

const FAKE: &str = r#"
LOG="$DIR/fake.log"
echo "ARGS $*" >> "$LOG"
echo "ENV $(env | cut -d= -f1 | sort | tr '\n' ' ')" >> "$LOG"
out() { printf '%s\n' "$1"; }
id_of() { printf '%s' "$1" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p'; }
chunk() { out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fake-ses","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"'"$1"'"}}}}'; }
OPTIONS='[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"m/a","options":[{"value":"m/a","name":"M A"},{"value":"m/b","name":"M B"}]},{"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":"default","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"},{"value":"default","name":"Default"}]}]'
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$LOG"
  id=$(id_of "$line")
  case "$line" in
    *'"method":"initialize"'*)
      resume='{}'; [ "$RESUME" = 1 ] && resume='{"resume":{}}'
      [ -f "$DIR/deletes" ] && resume='{"delete":{}}'
      out '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":'$([ "$LOAD" = 1 ] && echo true || echo false)',"mcpCapabilities":{"http":'$([ "$HTTP" = 1 ] && echo true || echo false)'},"promptCapabilities":{"audio":'$([ -f "$DIR/hears" ] && echo true || echo false)'},"sessionCapabilities":'$resume'},"authMethods":[{"id":"fake-login","name":"Login"}],"agentInfo":{"name":"Fake","version":"'$([ -f "$DIR/old" ] && echo 2.4.3 || echo 2.4.4)'"}}}' ;;
    *'"method":"authenticate"'*)
      out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32000,"message":"Authentication required"}}' ;;
    *'"method":"session/new"'*)
      if [ "$LOGIN" = 1 ]; then out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32000,"message":"Authentication required"}}'; continue; fi
      if [ -f "$DIR/flaky" ]; then rm "$DIR/flaky"; out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32603,"message":"Internal error"}}'; continue; fi
      touch "$DIR/ses"
      opts="$OPTIONS"; [ -f "$DIR/late-effort" ] && opts=$(printf '%s' "$OPTIONS" | sed 's/,{"id":"effort".*\]}\]$/]/')
      out '{"jsonrpc":"2.0","id":'$id',"result":{"sessionId":"fake-ses","configOptions":'"$opts"'}}' ;;
    *'"method":"session/resume"'*|*'"method":"session/load"'*)
      if [ -f "$DIR/ses" ]; then out '{"jsonrpc":"2.0","id":'$id',"result":{}}'
      else out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32002,"message":"session not found"}}'; fi ;;
    *'"method":"session/delete"'*)
      out '{"jsonrpc":"2.0","id":901,"method":"fs/read_text_file","params":{}}'
      case "$line" in *gone-already*) out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32002,"message":"session not found"}}' ;;
      *) out '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;; esac ;;
    *'"method":"session/set_config_option"'*)
      out '{"jsonrpc":"2.0","id":'$id',"result":{"configOptions":'"$OPTIONS"'}}' ;;
    *'"method":"session/prompt"'*)
      case "$line" in
        *login*) out '{"jsonrpc":"2.0","id":'$id',"error":{"code":-32000,"message":"Authentication required"}}' ;;
        *"was refused and did not run"*)
          chunk went-on
          out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn","usage":{"inputTokens":20,"outputTokens":2}}}' ;;
        *perm-in*|*perm-out*|*perm-cmd*|*perm-cancel*)
          case "$line" in *perm-in*) file=notes/a.md ;; *) file=/etc/passwd ;; esac
          call='{"toolCallId":"t1","kind":"edit","title":"edit","rawInput":{"filePath":"'$file'"}}'
          case "$line" in *perm-cmd*|*perm-cancel*) call='{"toolCallId":"t1","kind":"execute","title":"Show the status","rawInput":{"command":"git status"}}' ;; esac
          out '{"jsonrpc":"2.0","id":900,"method":"session/request_permission","params":{"sessionId":"fake-ses","toolCall":'"$call"',"options":[{"optionId":"always","name":"Always","kind":"allow_always"},{"optionId":"once","name":"Once","kind":"allow_once"},{"optionId":"no","name":"No","kind":"reject_once"}]}}'
          IFS= read -r answer
          printf '%s\n' "$answer" >> "$LOG"
          case "$answer" in *'"optionId":"once"'*) chunk allowed ;; *'"optionId":"no"'*) chunk refused ;; *) chunk other ;; esac
          case "$line" in *perm-cancel*) out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"cancelled","usage":{"inputTokens":100,"outputTokens":3}}}'; continue ;; esac
          out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn"}}' ;;
        *slow*|*stubborn*)
          chunk working
          while IFS= read -r more; do
            printf '%s\n' "$more" >> "$LOG"
            case "$more" in
              *'"method":"session/cancel"'*)
                case "$line" in *stubborn*) continue ;; esac
                out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"cancelled"}}'
                break ;;
            esac
          done ;;
        *echo*)
          text=$(printf '%s' "$line" | sed 's/.*"text":"\(.*\)"}\]}}$/\1/')
          chunk "$text"
          out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn"}}' ;;
        *)
          chunk o
          out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fake-ses","update":{"sessionUpdate":"tool_call","toolCallId":"c1","kind":"execute","title":"ls"}}}'
          out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fake-ses","update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed"}}}'
          chunk k
          out '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fake-ses","update":{"sessionUpdate":"usage_update","used":1,"size":2,"cost":{"amount":0.25,"currency":"USD"}}}}'
          out '{"jsonrpc":"2.0","id":'$id',"result":{"stopReason":"end_turn","usage":{"inputTokens":400,"outputTokens":5,"totalTokens":1012,"thoughtTokens":7,"cachedReadTokens":600}}}' ;;
      esac ;;
  esac
done
"#;

struct Rig {
    dir: tempfile::TempDir,
    config: AgentsConfig,
    setup: ChatSetup,
}

fn rig(load: bool, resume: bool, http: bool, login: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("opencode");
    let flag = |b: bool| if b { 1 } else { 0 };
    let script = format!("#!/bin/sh\nDIR='{}'\nLOAD={}\nRESUME={}\nHTTP={}\nLOGIN={}\nprintf '%s\\n' \"$OPENCODE_DB\" >> \"$DIR/databases\"\n{FAKE}", dir.path().display(), flag(load), flag(resume), flag(http), flag(login));
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut config = AgentsConfig::default();
    config.bins.insert("opencode".into(), bin);
    config.cancel_grace = Some(Duration::from_millis(400));
    let setup = ChatSetup {
        workdir: dir.path().join("work"),
        private_dir: dir.path().join("private"),
        session_id: "session-1".into(),
        model: Some("m/b".into()),
        effort: Some("high".into()),
        instructions: Some("You are a test bot.".into()),
        mcp: Some(McpEndpoint { url: "http://127.0.0.1:1/mcp".into(), key: "the-secret-key".into(), connections: vec![] }),
        ..Default::default()
    };
    std::fs::create_dir_all(&setup.private_dir).unwrap();
    Rig { dir, config, setup }
}

impl Rig {
    fn driver(&self) -> Agent {
        Agent::new(self.config.clone(), agents::spec("opencode").unwrap(), self.setup.clone())
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("fake.log")).unwrap_or_default()
    }
}

async fn turn(agent: &mut Agent, text: &str) -> Vec<Event> {
    agent.start_turn(text).await.unwrap();
    events(agent).await
}

async fn events(agent: &mut Agent) -> Vec<Event> {
    let mut events = vec![];
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), agent.next_event()).await.expect("turn ends").unwrap();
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

fn failure(events: &[Event]) -> String {
    match events.last() {
        Some(Event::Ended(End::Failed(why))) => why.clone(),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test]
async fn a_turn_streams_text_tools_and_usage_with_the_bots_model_effort_instructions_and_tools() {
    let rig = rig(true, true, true, false);
    let mut agent = rig.driver();
    let events = turn(&mut agent, "hello").await;
    // The text after a tool starts a paragraph.
    assert_eq!(said(&events), "o\n\nk");
    assert!(events.contains(&Event::ToolStarted { id: "c1".into(), name: "bash".into() }));
    assert!(events.contains(&Event::ToolEnded { id: "c1".into(), failed: false }));
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    let Some(Event::Usage(u)) = events.iter().find(|e| matches!(e, Event::Usage(_))) else { panic!("usage") };
    let m = &u.models[0];
    // OpenCode counts cached input and thinking apart, so neither is taken out again; thinking is output. The cost is
    // the session's total, a new session starting from zero; the model is the one the agent now runs.
    assert_eq!((m.input_tokens, m.output_tokens, m.cache_read_tokens, m.model.as_str()), (400, 12, 600, "m/b"));
    assert!((m.cost_usd.unwrap() - 0.25).abs() < 1e-9);

    let log = rig.log();
    assert!(log.contains("ARGS acp"), "{log}");
    // Only the passed variables and the agent's own reach it, and the key is on the wire, not in its arguments.
    let env = log.lines().find(|l| l.starts_with("ENV ")).unwrap();
    for name in env.trim_start_matches("ENV ").split_whitespace() {
        // The network's proxy and the certificates it trusts go along too, when the server has them.
        let network = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE"];
        assert!(
            network.contains(&name) || ["PATH", "HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "OPENCODE_DISABLE_AUTOUPDATE", "OPENCODE_CONFIG_CONTENT", "PWD", "SHLVL", "_", "OLDPWD"].contains(&name),
            "{name} reached the agent: {env}"
        );
    }
    assert!(env.contains("OPENCODE_DISABLE_AUTOUPDATE") && env.contains("OPENCODE_CONFIG_CONTENT"), "{env}");
    assert!(!log.lines().filter(|l| l.starts_with("ARGS")).any(|l| l.contains("the-secret-key")));
    let new = log.lines().find(|l| l.contains("session/new")).expect("a new session");
    assert!(new.contains(r#""type":"http""#) && new.contains("Bearer the-secret-key") && new.contains("http://127.0.0.1:1/mcp"), "{new}");
    let init = log.lines().find(|l| l.contains(r#""method":"initialize""#)).unwrap();
    assert!(init.contains(r#""terminal":false"#) && init.contains(r#""readTextFile":false"#), "{init}");
    assert!(log.contains(r#""configId":"model","sessionId":"fake-ses","value":"m/b""#) || log.contains(r#""value":"m/b""#), "{log}");
    assert!(log.contains(r#""value":"high""#), "{log}");
    let prompt = log.lines().find(|l| l.contains("session/prompt")).unwrap();
    assert!(prompt.contains("<instructions>\\nYou are a test bot.\\n</instructions>"), "{prompt}");
    assert_eq!(std::fs::read_to_string(rig.setup.private_dir.join("acp-opencode-session")).unwrap().trim(), "session-1 fake-ses");

    // A second turn in the same process is sent as it is, without the instructions again.
    let events = turn(&mut agent, "again").await;
    assert_eq!(said(&events), "o\n\nk");
    let prompts: Vec<_> = rig.log().lines().filter(|l| l.contains("session/prompt")).map(str::to_owned).collect();
    assert!(!prompts[1].contains("<instructions>"), "{}", prompts[1]);
    agent.close().await;
    assert!(!agent.is_open());

    // A new process resumes the session rather than opening another, and the model is the one already set.
    let mut agent = rig.driver();
    let events = turn(&mut agent, "third").await;
    assert_eq!(said(&events), "o\n\nk");
    let log = rig.log();
    assert_eq!(log.matches(r#""method":"session/new""#).count(), 1, "{log}");
    assert_eq!(log.matches(r#""method":"session/resume""#).count(), 1, "{log}");
    agent.close().await;
}

#[tokio::test]
async fn permission_requests_are_allowed_inside_the_folder_and_refused_outside_it() {
    let rig = rig(true, true, true, false);
    let mut agent = rig.driver();
    assert_eq!(said(&turn(&mut agent, "perm-in").await), "allowed");
    assert_eq!(said(&turn(&mut agent, "perm-out").await), "refused");
    agent.close().await;
}

#[tokio::test]
async fn an_agent_that_cannot_open_a_session_again_is_told_the_exchange_so_far() {
    // It can neither load nor resume.
    let rig = rig(false, false, true, false);
    let mut agent = rig.driver();
    assert_eq!(said(&turn(&mut agent, "echo one").await), "<instructions>\nYou are a test bot.\n</instructions>\n\necho one");
    agent.close().await;
    let mut agent = rig.driver();
    agent.set_recap(Some("Person: one\n\nYou: first".into()));
    let told = said(&turn(&mut agent, "echo two").await);
    assert!(told.starts_with("<instructions>"), "{told}");
    assert!(told.contains("This chat continues in a new session") && told.contains("Person: one\n\nYou: first") && told.ends_with("echo two"), "{told}");
    assert_eq!(rig.log().matches(r#""method":"session/new""#).count(), 2);
    assert_eq!(rig.log().matches("session/load").count() + rig.log().matches("session/resume").count(), 0);
    agent.close().await;

    // One that loads sessions gets the chat's own, and no recap.
    let rig = self::rig(true, false, true, false);
    let mut agent = rig.driver();
    turn(&mut agent, "echo one").await;
    agent.close().await;
    let mut agent = rig.driver();
    agent.set_recap(Some("Person: one".into()));
    assert_eq!(said(&turn(&mut agent, "echo two").await), "echo two");
    assert!(rig.log().contains(r#""method":"session/load""#));
    agent.close().await;
}

#[tokio::test]
async fn a_session_the_agent_no_longer_has_is_started_again_with_the_exchange() {
    let rig = rig(true, true, true, false);
    let mut agent = rig.driver();
    turn(&mut agent, "echo one").await;
    agent.close().await;
    // The agent lost its sessions meanwhile.
    std::fs::remove_file(rig.dir.path().join("ses")).unwrap();
    let mut agent = rig.driver();
    agent.set_recap(Some("Person: one".into()));
    let told = said(&turn(&mut agent, "echo two").await);
    assert!(told.contains("Person: one") && told.ends_with("echo two"), "{told}");
    assert_eq!(rig.log().matches(r#""method":"session/new""#).count(), 2);
    agent.close().await;
}

#[tokio::test]
async fn a_chat_that_moves_to_another_account_starts_a_session_there_and_is_told_the_exchange() {
    let rig = rig(true, true, true, false);
    let account = rig.dir.path().join("accounts/second");
    let on = |folder: Option<std::path::PathBuf>| Agent::new(rig.config.on_account(folder), agents::spec("opencode").unwrap(), rig.setup.clone());
    let mut agent = on(None);
    turn(&mut agent, "echo one").await;
    agent.close().await;

    let mut agent = on(Some(account.clone()));
    agent.set_recap(Some("Person: one".into()));
    let told = said(&turn(&mut agent, "echo two").await);
    assert!(told.contains("Person: one") && told.ends_with("echo two"), "{told}");
    agent.close().await;
    assert_eq!(rig.log().matches("session/resume").count(), 0, "a session of the other account is not asked for");

    // On the same account the session goes on, and the recap is not told.
    let mut agent = on(Some(account.clone()));
    agent.set_recap(Some("Person: one".into()));
    assert_eq!(said(&turn(&mut agent, "echo three").await), "echo three");
    agent.close().await;
    let database = account.join("opencode.db").display().to_string();
    assert_eq!(std::fs::read_to_string(rig.dir.path().join("databases")).unwrap().lines().collect::<Vec<_>>(), ["", &database, &database]);
}

#[tokio::test]
async fn a_missing_login_is_told_as_the_agents_own() {
    let rig = rig(true, true, true, true);
    let mut agent = rig.driver();
    let why = failure(&turn(&mut agent, "hello").await);
    assert!(why.contains("OpenCode is not signed in") && why.contains("opencode auth login"), "{why}");
    // The agent was asked once to authenticate with the way it offers, and still said no.
    assert!(rig.log().contains(r#""method":"authenticate""#) && rig.log().contains("fake-login"));
    agent.close().await;

    // Said in answer to a prompt, it is the same.
    let rig = self::rig(true, true, true, false);
    let mut agent = rig.driver();
    let why = failure(&turn(&mut agent, "login").await);
    assert!(why.contains("not signed in"), "{why}");
    agent.close().await;
}

#[tokio::test]
async fn a_cancelled_turn_ends_stopped_and_one_that_ignores_the_cancel_has_its_process_ended() {
    let rig = rig(true, true, true, false);
    let mut agent = rig.driver();
    agent.start_turn("slow").await.unwrap();
    loop {
        if agent.next_event().await == Some(Event::Text("working".into())) {
            break;
        }
    }
    agent.stop().await.unwrap();
    assert_eq!(events(&mut agent).await.last(), Some(&Event::Ended(End::Stopped)));
    assert!(agent.is_open(), "an agent that answered the cancel is kept");

    agent.start_turn("stubborn").await.unwrap();
    loop {
        if agent.next_event().await == Some(Event::Text("working".into())) {
            break;
        }
    }
    agent.stop().await.unwrap();
    let began = std::time::Instant::now();
    assert_eq!(events(&mut agent).await.last(), Some(&Event::Ended(End::Stopped)));
    assert!(began.elapsed() < Duration::from_secs(10));
    assert!(!agent.is_open(), "the process of one that ignored the cancel is ended");
}

#[tokio::test]
async fn an_agent_without_http_gets_no_tools_and_the_person_is_told_once() {
    let rig = rig(true, true, false, false);
    let mut agent = rig.driver();
    let first = said(&turn(&mut agent, "hello").await);
    assert!(first.starts_with("(This agent cannot take the app's tools over HTTP"), "{first}");
    assert!(rig.log().lines().find(|l| l.contains("session/new")).unwrap().contains(r#""mcpServers":[]"#));
    assert_eq!(said(&turn(&mut agent, "again").await), "o\n\nk");
    agent.close().await;
}

#[tokio::test]
async fn an_agent_that_is_not_installed_says_so_and_its_models_are_read_from_a_session() {
    let mut config = AgentsConfig::default();
    config.bins.insert("gemini".into(), "/nonexistent/gemini".into());
    let spec = agents::spec("gemini").unwrap();
    assert!(!config.installed(spec));
    let setup = ChatSetup { workdir: std::env::temp_dir().join("agents-not-installed"), ..Default::default() };
    let mut agent = Agent::new(config.clone(), spec, setup);
    let err = agent.start_turn("hi").await.unwrap_err();
    assert!(err.to_string().contains("Gemini CLI is not installed on the server"), "{err}");

    let rig = rig(true, true, true, false);
    let spec = agents::spec("opencode").unwrap();
    assert!(rig.config.installed(spec));
    let list = agents::models(&rig.config, spec, &rig.dir.path().join("scratch")).await.unwrap();
    assert_eq!(list.models, [("m/a".to_owned(), "M A".to_owned()), ("m/b".to_owned(), "M B".to_owned())]);
    assert_eq!(list.current.as_deref(), Some("m/a"));
}

#[tokio::test]
async fn a_model_the_agent_does_not_list_fails_the_turn_instead_of_running_on_another() {
    let mut rig = rig(true, true, true, false);
    rig.setup.model = Some("m/zzz".into());
    let mut agent = rig.driver();
    let why = failure(&turn(&mut agent, "hello").await);
    assert!(why.contains("OpenCode has no model m/zzz"), "{why}");
    agent.close().await;
}

struct Answers {
    decision: Decision,
    asked: std::sync::Mutex<Vec<PermissionRequest>>,
}

impl PermissionGate for Answers {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        self.asked.lock().unwrap().push(request);
        let decision = self.decision.clone();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            decision
        })
    }
}

#[tokio::test]
async fn with_a_gate_a_permission_inside_the_folder_is_decided_by_it_and_outside_stays_refused() {
    for (decision, want, option) in [(Decision::Allow, "allowed", "once"), (Decision::Deny("no".into()), "refused", "no")] {
        let mut rig = rig(true, true, true, false);
        let gate = std::sync::Arc::new(Answers { decision, asked: Default::default() });
        rig.setup.permissions = Some(Gate(gate.clone()));
        let mut agent = rig.driver();
        assert_eq!(said(&turn(&mut agent, "perm-cmd").await), want);
        {
            let asked = gate.asked.lock().unwrap();
            assert_eq!(asked.len(), 1);
            assert_eq!((asked[0].tool.as_str(), asked[0].command.as_deref(), asked[0].summary.as_deref()), ("Bash", Some("git status"), Some("Show the status")));
        }
        assert!(rig.log().contains(&format!(r#""optionId":"{option}""#)), "the once-only option is chosen, never the kept rule: {}", rig.log());
        // A file outside the folder is refused before the gate hears of it.
        assert_eq!(said(&turn(&mut agent, "perm-out").await), "refused");
        assert_eq!(gate.asked.lock().unwrap().len(), 1);
        agent.close().await;
    }
}

#[tokio::test]
async fn an_agent_that_fails_inside_while_opening_its_session_is_started_once_more() {
    let rig = rig(true, true, true, false);
    std::fs::write(rig.dir.path().join("flaky"), "").unwrap();
    let mut agent = rig.driver();
    let events = turn(&mut agent, "echo again").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)), "{events:?}");
    assert!(said(&events).ends_with("echo again"), "{events:?}");
    assert_eq!(rig.log().matches(r#""method":"initialize""#).count(), 2, "a second process was started");
}

#[tokio::test]
async fn the_effort_is_set_from_the_levels_the_bot_s_model_offers() {
    let rig = rig(true, true, true, false);
    // The effort is offered only once the model is chosen.
    std::fs::write(rig.dir.path().join("late-effort"), "").unwrap();
    let mut agent = rig.driver();
    let events = turn(&mut agent, "echo hi").await;
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)), "{events:?}");
    let log = rig.log();
    assert!(log.contains(r#""configId":"model","value":"m/b""#), "{log}");
    assert!(log.contains(r#""configId":"effort","value":"high""#), "{log}");
}

#[tokio::test]
async fn an_agent_that_takes_sound_is_given_a_voice_note_and_another_is_not() {
    for hears in [true, false] {
        let rig = rig(false, false, true, false);
        if hears {
            std::fs::write(rig.dir.path().join("hears"), "").unwrap();
        }
        std::fs::create_dir_all(&rig.setup.workdir).unwrap();
        std::fs::write(rig.setup.workdir.join("voice-7.ogg"), b"OggS\0\x02").unwrap();
        let mut agent = rig.driver();
        turn(&mut agent, "Files sent with this message, in your working folder:\n- voice-7.ogg (application/octet-stream, 6 bytes)").await;
        let log = rig.log();
        let sent: serde_json::Value = serde_json::from_str(log.lines().find(|l| l.contains("session/prompt")).unwrap()).unwrap();
        let sound = sent["params"]["prompt"].get(1).cloned();
        let given = serde_json::json!({ "type": "audio", "mimeType": "audio/ogg", "data": "T2dnUwAC" });
        assert_eq!(sound, hears.then_some(given));
        agent.close().await;
    }
}

#[tokio::test]
async fn a_turn_the_agent_ends_at_a_refusal_goes_on_with_the_reason_and_counts_as_one() {
    let mut rig = rig(true, true, true, false);
    let gate = std::sync::Arc::new(Answers { decision: Decision::Deny("not on a Sunday".into()), asked: Default::default() });
    rig.setup.permissions = Some(Gate(gate));
    let mut agent = rig.driver();
    let events = turn(&mut agent, "perm-cancel").await;
    assert!(said(&events).ends_with("went-on"), "{events:?}");
    assert_eq!(events.last(), Some(&Event::Ended(End::Done)));
    let used: Vec<_> = events.iter().filter_map(|e| if let Event::Usage(u) = e { Some(&u.models[0]) } else { None }).collect();
    assert_eq!(used.iter().map(|m| (m.input_tokens, m.output_tokens)).collect::<Vec<_>>(), [(120, 5)], "both prompts, told once");
    assert!(rig.log().lines().any(|l| l.contains("session/prompt") && l.contains("not on a Sunday")), "{}", rig.log());
    agent.close().await;
}

#[tokio::test]
async fn a_bot_that_asks_first_is_stopped_at_a_step_taken_without_asking_and_not_run_on_an_older_version() {
    let mut rig = rig(true, true, true, false);
    let gate = std::sync::Arc::new(Answers { decision: Decision::Allow, asked: Default::default() });
    rig.setup.permissions = Some(Gate(gate));
    let mut agent = rig.driver();
    let why = failure(&turn(&mut agent, "hello").await);
    assert!(why.contains("took a step without asking"), "{why}");
    assert!(!agent.is_open(), "its process is ended, so no step follows");
    agent.close().await;

    std::fs::write(rig.dir.path().join("old"), "").unwrap();
    let mut agent = rig.driver();
    let why = failure(&turn(&mut agent, "hello").await);
    assert!(why.contains("2.4.4 or later") && why.contains("2.4.3"), "{why}");
    agent.close().await;
    // Without a gate the older one runs as before.
    rig.setup.permissions = None;
    let mut agent = rig.driver();
    assert_eq!(turn(&mut agent, "echo hi").await.last(), Some(&Event::Ended(End::Done)));
    agent.close().await;
}

#[tokio::test]
async fn a_system_note_geminis_model_makes_up_is_left_out_and_the_answers_end_is_kept() {
    let mut r = rig(true, true, true, false);
    let bin = r.config.bins["opencode"].clone();
    r.config.bins.insert("antigravity".into(), bin);
    let mut agent = Agent::new(r.config.clone(), agents::spec("antigravity").unwrap(), r.setup.clone());
    let sentence = "The following is a <SYSTEM_MESSAGE> not actually sent by the user.";
    let e = turn(&mut agent, &format!("echo Waiting.{sentence}\n\n<SYSTEM_MESSAGE>\nexit code 0")).await;
    assert!(said(&e).ends_with("Waiting."), "{e:?}");
    assert_eq!(e.last(), Some(&Event::Ended(End::Done)));
    // Held back to the last moment, as the note's first line; it was the answer.
    let e = turn(&mut agent, &format!("echo It says: {sentence}")).await;
    assert!(said(&e).ends_with(sentence), "{e:?}");
    assert_eq!(e.last(), Some(&Event::Ended(End::Done)));
}

#[tokio::test]
async fn an_agent_deletes_the_sessions_of_deleted_chats_when_it_says_it_can() {
    let rig = rig(true, true, true, false);
    let (place, data) = (rig.dir.path().join("forget"), rig.dir.path().to_path_buf());
    let ids = ["gone-already".to_owned(), "ses-2".to_owned()];
    let ask = || agents::forget::sessions(rig.config.clone(), agents::spec("opencode").unwrap(), &place, &data, &ids);
    assert!(!ask().await.unwrap());
    assert!(!rig.log().contains("session/delete"), "one that cannot is not asked");
    std::fs::write(rig.dir.path().join("deletes"), "").unwrap();
    assert!(ask().await.unwrap());
    let log = rig.log();
    assert!(log.contains(r#""sessionId":"gone-already""#) && log.contains(r#""sessionId":"ses-2""#), "one it no longer has does not keep the next: {log}");
    assert!(!log.contains("session/new") && !log.contains("session/prompt"), "{log}");
}
