//! Tool calls that outlast what their agent gives one. Google's agents end a tool call after three minutes and tell
//! their model it failed, while a card may wait on the person for nine and another bot's answer or a video for ten. The
//! work was lost then, or done twice as the bot tried again.
//!
//! So for these agents a call is answered shortly before that: it still runs, and the bot asks for its answer with
//! [`NAME`], as often as it takes. The call itself goes on where it was, with what it holds (that this chat waits for
//! another bot, the card's answer on its way), so nothing is asked, sent or paid for twice. A call no turn waits for any
//! more ends as one does whose agent hangs up.

use crate::App;
use crate::mcp::{Caller, Tool};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tokio::task::JoinHandle;

pub const NAME: &str = "wait_for_call";

/// The engines whose agent gives a tool call three minutes.
const SHORT: &[&str] = &["gemini", "antigravity"];

/// How long one request of theirs stays open: under the three minutes, with room for the answer to get there.
const EACH: Duration = Duration::from_secs(165);

/// A call's work; dropped, it ends.
struct Work(JoinHandle<Value>);

impl Drop for Work {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Call {
    chat: String,
    /// The turn it was made in; it does not outlast that.
    turn: Option<String>,
    work: Work,
}

/// The calls that wait to be asked about again, by id. They go when their turn ends, so there are never more than the
/// running turns made.
pub struct LongCalls {
    calls: Mutex<HashMap<String, Call>>,
    /// [`EACH`] in milliseconds, for a test to shorten.
    pub each_ms: AtomicU64,
}

impl Default for LongCalls {
    fn default() -> Self {
        LongCalls { calls: Mutex::default(), each_ms: AtomicU64::new(EACH.as_secs() * 1000) }
    }
}

impl LongCalls {
    /// Ends the calls `chat` still has: its turn is over, or the chat is gone.
    pub(crate) fn turn_ended(&self, chat: &str) {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner).retain(|_, c| c.chat != chat);
    }

    fn take(&self, id: &str, chat: &str) -> Option<Call> {
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.get(id).is_some_and(|c| c.chat == chat).then(|| calls.remove(id)).flatten()
    }
}

/// Whether an agent on `engine` is given its long calls' answers in parts.
pub(crate) fn needed(engine: Option<&str>) -> bool {
    engine.is_some_and(|e| SHORT.contains(&e))
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Get the answer of a tool call that was still running: when a tool answers with status \"running\" \
                      and a call id, call this with that id at once, and again while it says the same. Do not make the \
                      first call again: its work goes on, and would be done twice.",
        input_schema: json!({
            "type": "object",
            "properties": { "call": { "type": "string", "description": "The id from the answer that said the call still runs." } },
            "required": ["call"]
        }),
    }
}

/// Runs a tool call: its answer, or word that it still runs.
pub(crate) async fn run(app: &App, caller: &Caller, call: impl Future<Output = Value> + Send + 'static) -> Value {
    let turn = app.hub.running_turn(&caller.chat).await;
    wait(app, crate::new_id(), Call { chat: caller.chat.clone(), turn, work: Work(tokio::spawn(call)) }).await
}

/// The [`NAME`] tool.
pub(crate) async fn go_on(app: &App, caller: &Caller, args: &Value) -> Value {
    let id = args.get("call").and_then(Value::as_str).unwrap_or_default();
    match app.long_calls.take(id, &caller.chat) {
        Some(call) => wait(app, id.to_owned(), call).await,
        None => failed("No call of this turn runs under that id: its answer was given already, or the turn it was made in ended."),
    }
}

/// Waits on the call for as long as one request may. While it does, the call is this request's: an agent that hangs up
/// ends it.
async fn wait(app: &App, id: String, mut call: Call) -> Value {
    let each = Duration::from_millis(app.long_calls.each_ms.load(Ordering::Relaxed));
    match tokio::time::timeout(each, &mut call.work.0).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(e)) => {
            tracing::error!(chat = call.chat, "a tool call's task failed: {e}");
            failed("The tool failed inside the server.")
        }
        Err(_) if app.hub.running_turn(&call.chat).await != call.turn => failed("The turn this call was made in ended, and the call with it."),
        Err(_) => {
            let said = json!({
                "status": "running",
                "call": id,
                "next": format!("The call still runs. Call {NAME} with this id now to get its answer; do not make the call again and do not end your turn, which would end it."),
            });
            app.long_calls.calls.lock().unwrap_or_else(PoisonError::into_inner).insert(id, call);
            json!({ "content": [{ "type": "text", "text": said.to_string() }] })
        }
    }
}

fn failed(why: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": why }], "isError": true })
}
