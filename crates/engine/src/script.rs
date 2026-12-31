//! A driver that answers without any agent: it writes back the person's text a few characters at a time.
//! The server and both clients are tested with it, so no real turn is spent on them.
//!
//! A long answer comes in as many pieces as a middling one, each of them longer: what a turn is told (notes, the
//! conversation so far, a routine's run) is written back too, and four characters at a time a test waited half a
//! minute for a few thousand of them.
//!
//! `which model` in what is asked answers `model: <name>` of the model the chat's agent was started on, or `model: none`,
//! and `which instructions` the bot's own instructions it was started with.
//!
//! In a group chat, `say "words"` in what is asked answers exactly those words, `(at)` read as `@` (so a test can make a bot name another), and `recall` answers everything the session was told.
//! `pass-on (at)Ada (at)Bora` answers the same words, so the bots named ask each other on and on in answers that stay short.
//!
//! Text with the word `think` starts with a thought, `blank` with one without words, as Claude Code gives them; `tool` adds one tool call; `fail` ends the turn failed; `hush` answers only `NO_REPLY`, as a
//! routine's bot with nothing to report; a request for a meeting's minutes (it asks for "only a JSON object") is answered with
//! fixed minutes, and a request for advice on a routine (it asks for "one JSON object and nothing else") with fixed advice (which ends well even when the runs it reads failed), unless it holds `[plain]`, which is answered as any text is, so the fallback for an answer without JSON can be tried; `slow` writes slowly, `slowest` takes minutes. A turn that ends reports one
//! token per character and costs a cent, or what follows `spend ` (`spend 2.5`). `permit Bash "git status"` (or `permit Edit
//! "src/a.rs"`, or `permit mcp__pay__refund {"amount": 20}` with the tool's input as JSON) asks the chat's permission gate for that step mid-turn and writes back what it decided; without a gate
//! the step is allowed, as an agent with full access would have it. `spending 0.5` tells halfway that the turn has spent
//! that much so far. `which account` answers `account: <key>, credential: <kind>` of the account the chat's agent was
//! started on (`default`, `sign-in` for the server's own sign-in). `limit-on:<key>` ends the turn failed with a usage
//! limit when it runs on that account, after whatever else it did, so a turn that acted can be told from one that did not.
//! `fail-saying:<text>` ends the turn failed with the rest of the message as what it failed with. `leaves-emoji` calls
//! the tool that puts an emoji on the person's message before it writes.

use crate::{Decision, End, Event, Gate, ModelUsage, PermissionRequest, Usage};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Default)]
pub struct Script {
    queue: VecDeque<Event>,
    step: Duration,
    running: bool,
    gate: Option<Gate>,
    /// A permission request that is not decided yet, and what the turn goes on with when it is.
    held: Option<Held>,
    /// The model the turns run on, for `which model` to answer.
    model: Option<String>,
    /// The account the turns run on, as its key and the kind of credential (`sign-in` for the default).
    account: Option<(String, String)>,
    /// The bot's own instructions the turns run with, for `which instructions` to answer.
    instructions: Option<String>,
}

/// The characters written at a time, and the most pieces an answer is written in before the pieces grow instead.
const PIECE: usize = 4;
const PIECES: usize = 32;

struct Held {
    decision: tokio::sync::oneshot::Receiver<Decision>,
    tail: VecDeque<Event>,
}

/// The step `permit Tool "arg"` names.
fn permit(text: &str) -> Option<PermissionRequest> {
    let rest = text.split_once("permit ")?.1;
    let (tool, rest) = rest.split_once(' ')?;
    if rest.starts_with('{') {
        let input = serde_json::from_str(&rest[..=rest.rfind('}')?]).ok()?;
        return Some(PermissionRequest { tool: tool.into(), command: None, input, summary: None });
    }
    let arg = rest.strip_prefix('"')?.split_once('"')?.0.to_owned();
    Some(if tool == "Bash" {
        PermissionRequest { tool: tool.into(), command: Some(arg.clone()), input: serde_json::json!({ "command": arg }), summary: None }
    } else if tool == crate::claude::PLAN_TOOL {
        PermissionRequest { tool: tool.into(), command: None, input: serde_json::json!({ "plan": arg }), summary: None }
    } else {
        PermissionRequest { tool: tool.into(), command: None, input: serde_json::json!({ "file_path": arg }), summary: None }
    })
}

impl Script {
    pub fn new() -> Self {
        Script::default()
    }

    /// A script whose steps that ask leave go to `gate`.
    pub fn with_gate(gate: Option<Gate>) -> Self {
        Script { gate, ..Script::default() }
    }

    /// A script that says it ran on `model` (none for the agent's own) when asked `which model`.
    pub fn with_model(mut self, model: Option<String>) -> Self {
        self.model = model;
        self
    }

    /// A script that says it was given `instructions` when asked `which instructions`.
    pub fn with_instructions(mut self, instructions: Option<String>) -> Self {
        self.instructions = instructions;
        self
    }

    /// A script that says it ran on the account `key` with a credential of `kind` when asked `which account`.
    pub fn with_account(mut self, account: Option<(String, String)>) -> Self {
        self.account = account;
        self
    }

    pub async fn start_turn(&mut self, text: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.running, "a turn is already running");
        self.running = true;
        // What a new session is told of what came before is not what it is asked: only what follows it holds the
        // words this script reads, and `recall` gives all of it.
        // How a routine's run writes its answer is only named in both: whole, it would fill what is kept of a step.
        let text = text.replace(crate::REPORT_NOTE, "[report note]");
        let told = text.as_str();
        let text = told.rsplit_once(crate::TOLD_END).map_or(told, |(_, asked)| asked.trim_start());
        // Nor is what time it is, which goes before everything else.
        let text = text.strip_prefix(crate::NOW).and_then(|t| t.split_once("\n\n")).map_or(text, |(_, asked)| asked);
        self.step = if text.contains("slowest") {
            Duration::from_secs(3)
        } else if text.contains("slow") {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(30)
        };
        // What a group chat's bot is asked is the last paragraph; the paragraphs before it are what it was told.
        let asked = text.rsplit("\n\n").next().unwrap_or(text);
        let answer = if let Some(said) = asked.split_once("say \"").and_then(|(_, rest)| rest.split_once('"')) {
            // `(at)` stands for `@`, so what asks for the answer does not name the bot the answer names.
            said.0.replace("(at)", "@")
        } else if let Some((_, on)) = asked.split_once("pass-on ") {
            format!("pass-on {}", on.replace("(at)", "@"))
        } else if asked.contains("recall") {
            // Everything the session was told, with the @ of a mention made harmless so it does not reach another bot.
            told.replace('@', "(at)")
        } else if text.contains("which account") {
            match &self.account {
                Some((key, kind)) => format!("account: {key}, credential: {kind}"),
                None => "account: none".to_owned(),
            }
        } else if text.contains("which instructions") {
            format!("instructions: {}", self.instructions.as_deref().unwrap_or("none"))
        } else if text.contains("which model") {
            format!("model: {}", self.model.as_deref().unwrap_or("none"))
        } else if text.contains("hush") {
            "NO_REPLY".to_owned()
        } else if text.contains("Answer with only a JSON object") && !text.contains("[plain]") {
            MINUTES.to_owned()
        } else if text.contains("Reply with one JSON object and nothing else") && !text.contains("[plain]") {
            ADVICE.to_owned()
        } else {
            format!("You wrote: {text}")
        };
        let chars: Vec<char> = answer.chars().collect();
        // `slowest` is there to outlast whatever a test does, so its pieces stay small however long it gets.
        let piece = if text.contains("slowest") { PIECE } else { PIECE.max(chars.len().div_ceil(PIECES)) };
        let (first, rest) = chars.split_at(chars.len() / 2);
        if text.contains("blank") {
            self.queue.push_back(Event::Thought(String::new()));
        }
        if text.contains("think") {
            for chunk in ["**Reading the message**\n\n", "The person asked ", "for a thought first."] {
                self.queue.push_back(Event::Thought(chunk.into()));
            }
        }
        if text.contains("leaves-emoji") {
            let name = format!("mcp__{}__react", crate::MCP_SERVER_NAME);
            self.queue.push_back(Event::ToolStarted { id: "emoji-1".into(), name });
            self.queue.push_back(Event::ToolEnded { id: "emoji-1".into(), failed: false });
        }
        for chunk in first.chunks(piece) {
            self.queue.push_back(Event::Text(chunk.iter().collect()));
        }
        // `spending 0.5`: what the turn has spent so far, told halfway, as Claude tells it.
        if let Some(usd) = text.split_once("spending ").and_then(|(_, rest)| rest.split_whitespace().next()?.parse::<f64>().ok()) {
            let models = vec![ModelUsage { model: "script".into(), output_tokens: 1, cost_usd: Some(usd), ..Default::default() }];
            self.queue.push_back(Event::Spent(Usage { models }));
        }
        // `loadskill:<name>`: a step loaded that skill.
        if let Some(name) = text.split_once("loadskill:").and_then(|(_, rest)| rest.split_whitespace().next()) {
            self.queue.push_back(Event::SkillLoaded { skill: name.to_owned(), path: None });
        }
        let step = permit(asked);
        let mark = step.is_some().then(|| {
            let name = step.as_ref().map(|r| r.tool.clone()).unwrap_or_default();
            self.queue.push_back(Event::ToolStarted { id: "permit-1".into(), name });
            self.queue.len()
        });
        // `retrying`: the model's service was asked again, as Claude tells it.
        if text.contains("retrying") {
            self.queue.push_back(Event::Notice(crate::Notice::Retrying { tries: Some((1, 10)), reachable: true }));
        }
        // `cut off`: a message lost in the middle, which comes anew.
        if text.contains("cut off") {
            self.queue.push_back(Event::Text("You wro".into()));
            self.queue.push_back(Event::TakenBack("You wro".into()));
        }
        // `failing 6`: the same command failing the same way six times in a row.
        if let Some(times) = text.split_once("failing ").and_then(|(_, rest)| rest.split_whitespace().next()?.parse::<usize>().ok()) {
            for i in 0..times {
                let id = format!("failing-{i}");
                self.queue.push_back(Event::ToolStarted { id: id.clone(), name: "Bash".into() });
                self.queue.push_back(Event::ToolTitled { id: id.clone(), title: "make test".into() });
                self.queue.push_back(Event::ToolError { id: id.clone(), error: "make: *** [test] Error 1".into() });
                self.queue.push_back(Event::ToolEnded { id, failed: true });
            }
        }
        // `looking 3`: the same command run three times in a row, working each time.
        if let Some(times) = text.split_once("looking ").and_then(|(_, rest)| rest.split_whitespace().next()?.parse::<usize>().ok()) {
            for i in 0..times {
                let id = format!("looking-{i}");
                self.queue.push_back(Event::ToolStarted { id: id.clone(), name: "Bash".into() });
                self.queue.push_back(Event::ToolAsked { id: id.clone(), digest: 7, command: None });
                self.queue.push_back(Event::ToolEnded { id, failed: false });
            }
        }
        // `checks "make test" on turn 3`: the command is run in every turn, and ends well in the one whose words say it is
        // that turn. `checks "make test" left`: it goes on in the background, which looks as if it had ended well.
        if let Some((command, then)) = text.split_once("checks \"").and_then(|(_, rest)| rest.split_once('"')) {
            let id = "check-1".to_owned();
            let on = then.strip_prefix(" on ").and_then(|t| t.lines().next()).unwrap_or_default();
            let left = then.starts_with(" left");
            self.queue.push_back(Event::ToolStarted { id: id.clone(), name: "Bash".into() });
            self.queue.push_back(Event::ToolAsked { id: id.clone(), digest: 8, command: Some(crate::step_input::command_digest(command)) });
            if left {
                self.queue.push_back(Event::CommandUnsure { id: id.clone() });
            }
            self.queue.push_back(Event::ToolEnded { id, failed: !left && !text.contains(&format!("This is {on} of")) });
        }
        if text.contains("tool") {
            self.queue.push_back(Event::ToolStarted { id: "tool-1".into(), name: "Bash".into() });
            self.queue.push_back(Event::ToolTitled { id: "tool-1".into(), title: "Running the script's command".into() });
            self.queue.push_back(Event::ToolEnded { id: "tool-1".into(), failed: false });
            self.queue.push_back(Event::Text("\n\n".into()));
        }
        for chunk in rest.chunks(piece) {
            self.queue.push_back(Event::Text(chunk.iter().collect()));
        }
        self.queue.push_back(Event::Usage(Usage {
            models: vec![ModelUsage {
                model: "script".into(),
                input_tokens: text.chars().count() as u64,
                output_tokens: chars.len() as u64,
                // `unpriced`: a model whose price nobody knows.
                cost_usd: (!text.contains("unpriced")).then(|| spend(text).unwrap_or(0.01)),
                ..Default::default()
            }],
        }));
        let limited = self.account.as_ref().is_some_and(|(key, _)| text.contains(&format!("limit-on:{key}")));
        let end = if limited {
            End::Failed("You've hit your limit · resets 3pm".into())
        } else if text.contains("lose-session") && !text.contains("continues in a new session") {
            End::Failed("No conversation found with session ID: script".into())
        } else if text.contains("takes every step") {
            End::Failed(crate::OUT_OF_STEPS.into())
        } else if let Some((_, said)) = text.split_once("fail-saying:") {
            End::Failed(said.trim().to_owned())
        } else if text.contains("fail") && answer != ADVICE {
            End::Failed("The script was asked to fail.".into())
        } else {
            End::Done
        };
        self.queue.push_back(Event::Ended(end));
        if let (Some(mark), Some(request)) = (mark, step) {
            let tail = self.queue.split_off(mark);
            let (tx, decision) = tokio::sync::oneshot::channel();
            match &self.gate {
                Some(gate) => {
                    let decide = gate.0.decide(request);
                    tokio::spawn(async move {
                        let _ = tx.send(decide.await);
                    });
                }
                None => {
                    let _ = tx.send(Decision::Allow);
                }
            }
            self.held = Some(Held { decision, tail });
        }
        Ok(())
    }

    pub async fn next_event(&mut self) -> Option<Event> {
        if !self.running {
            return std::future::pending().await;
        }
        tokio::time::sleep(self.step).await;
        if self.queue.is_empty()
            && let Some(held) = &mut self.held
        {
            // Cancel-safe: a stop while the request waits leaves it here, and `stop` drops it.
            let decision = (&mut held.decision).await.unwrap_or(Decision::Deny("The request was dropped.".into()));
            let tail = self.held.take().map(|h| h.tail).unwrap_or_default();
            let (said, failed) = match decision {
                Decision::Allow => ("\n\npermit: allowed\n\n".to_owned(), false),
                Decision::Deny(why) => (format!("\n\npermit: refused: {why}\n\n"), true),
            };
            self.queue.push_back(Event::ToolEnded { id: "permit-1".into(), failed });
            self.queue.push_back(Event::Text(said));
            self.queue.extend(tail);
        }
        let event = self.queue.pop_front()?;
        if matches!(event, Event::Ended(_)) {
            self.running = false;
        }
        Some(event)
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        if self.running {
            self.held = None;
            self.queue.clear();
            self.queue.push_back(Event::Ended(End::Stopped));
        }
        Ok(())
    }

    pub async fn close(&mut self) {}
}

/// The minutes the script writes when asked for them.
const MINUTES: &str = r#"{"title":"Script minutes","summary":"The team met and agreed to ship on Friday.","decisions":["Ship on Friday"],"actions":[{"text":"Send the offer","owner":"Ayşe","due":"2026-12-10"},{"text":"Book the room","owner":"","due":null}],"questions":["Who pays for the trip?"]}"#;
/// What a request for advice on a routine is answered with.
const ADVICE: &str = r#"{"why":"The last runs reported the same thing each time.","prompt":"Report only what changed since the last run."}"#;

/// The amount after `spend ` in the text.
fn spend(text: &str) -> Option<f64> {
    let rest = &text[text.find("spend ")? + 6..];
    rest.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_back_the_text_and_ends() {
        let mut s = Script::new();
        s.start_turn("hi tool").await.unwrap();
        let mut text = String::new();
        let mut tools = 0;
        loop {
            match s.next_event().await.unwrap() {
                Event::Text(t) => text.push_str(&t),
                Event::ToolStarted { .. } => tools += 1,
                Event::TakenBack(_) | Event::ToolEnded { .. } | Event::ToolTitled { .. } | Event::Writing { .. } | Event::ToolAsked { .. } | Event::CommandUnsure { .. } | Event::ToolError { .. } | Event::Thought(_) | Event::Spent(_) | Event::Trouble(_) | Event::Plan(_) | Event::Notice(_) | Event::SummingUp(_) | Event::SkillLoaded { .. } => {}
                Event::Usage(u) => assert_eq!(u.models[0].cost_usd, Some(0.01)),
                Event::Ended(end) => {
                    assert_eq!(end, End::Done);
                    break;
                }
            }
        }
        assert_eq!(text.replace("\n\n", ""), "You wrote: hi tool");
        assert_eq!(tools, 1);
    }

    /// The pieces of text a turn asked `asked` writes.
    async fn pieces(asked: &str) -> Vec<String> {
        let mut s = Script::new();
        s.start_turn(asked).await.unwrap();
        s.queue.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.clone()) } else { None }).collect()
    }

    #[tokio::test]
    async fn a_long_answer_takes_no_more_pieces_than_a_middling_one_and_loses_nothing() {
        let short = pieces("hello there").await;
        assert!(short.iter().all(|p| p.chars().count() <= PIECE), "{short:?}");
        let words = "ş".repeat(5_000);
        let long = pieces(&words).await;
        assert!(long.len() <= PIECES + 1, "{}", long.len());
        assert_eq!(long.concat(), format!("You wrote: {words}"));
        // `slowest` goes on for minutes whatever its length.
        let slowest = pieces(&format!("slowest {words}")).await;
        assert!(slowest.len() > 1_000, "{}", slowest.len());
    }

    #[test]
    fn the_text_sets_what_a_turn_costs() {
        assert_eq!(spend("please spend 2.5 now"), Some(2.5));
        assert_eq!(spend("spend"), None);
        assert_eq!(spend("hello"), None);
    }

    #[tokio::test]
    async fn stop_ends_the_turn_stopped() {
        let mut s = Script::new();
        s.start_turn("a long text to write back").await.unwrap();
        s.next_event().await.unwrap();
        s.stop().await.unwrap();
        assert_eq!(s.next_event().await, Some(Event::Ended(End::Stopped)));
    }
}
