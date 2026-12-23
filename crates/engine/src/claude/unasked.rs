//! What the CLI writes while no turn runs. Work the agent left running in the background (a command started with
//! `run_in_background`, a sub-agent) tells the CLI when it ends, and the CLI then answers on its own: a
//! `task_notification`, a new `init`, the answer, and a `result` of its own, as a turn the person did not ask for.
//! The lines are kept until that answer shows, and then taken as a turn the driver runs like any other; the rest of
//! what comes between turns (summaries of the work, the list of background tasks, the end of the last turn) is let go.

use super::Claude;
use crate::BackgroundWork;
use std::collections::VecDeque;

/// The most lines kept between turns; older ones are let go.
const KEPT: usize = 500;

/// How long a process with background work still running may sit without a turn: the work's end is answered only
/// by the process that started it.
pub const BACKGROUND_IDLE: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

/// The work running in the background, as the CLI's list of it says; none when the line is not that list.
fn background_listed(line: &str) -> Option<Vec<BackgroundWork>> {
    if !line.contains("background_tasks_changed") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    if v.get("subtype").and_then(serde_json::Value::as_str) != Some("background_tasks_changed") {
        return None;
    }
    let words = |t: &serde_json::Value, key: &str| t.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
    let tasks = v.get("tasks").and_then(serde_json::Value::as_array);
    Some(tasks.into_iter().flatten().map(|t| BackgroundWork { id: words(t, "task_id"), what: words(t, "description"), since: t.get("start_time").and_then(serde_json::Value::as_i64) }).collect())
}

/// What ended a wait between turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Woke {
    /// The agent started answering on its own; the driver runs that answer as a turn.
    Answer,
    /// Work in the background began or ended, and no turn runs.
    Background,
}

/// How long after the CLI says background work ended its answer is waited for before a turn of the person's starts;
/// the CLI starts it at once (well under a second when tried), and one that never comes holds the person back no
/// longer than this.
const ANSWER_DUE: std::time::Duration = std::time::Duration::from_secs(5);

/// The lines read since the last turn ended, and when the CLI last said background work ended.
#[derive(Default)]
pub(super) struct Between {
    lines: VecDeque<String>,
    notified: Option<tokio::time::Instant>,
    /// An answer begun on its own was let go of: its lines are skipped up to its `result`.
    skipping: bool,
    /// The lines of a turn the agent started, fed before anything read after them.
    pub(super) adopted: VecDeque<String>,
}

#[derive(Debug, PartialEq)]
enum Kind {
    /// The model writes: an answer is under way.
    Answer,
    /// Background work ended; the CLI is about to answer about it.
    Notified,
    /// A turn ended.
    Result,
    Other,
}

fn kind(line: &str) -> Kind {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Kind::Other };
    // A sub-agent's lines carry the call they belong to; only the main conversation answers the person.
    let top_level = v.get("parent_tool_use_id").is_none_or(serde_json::Value::is_null);
    match v.get("type").and_then(serde_json::Value::as_str) {
        Some("assistant" | "stream_event") if top_level => Kind::Answer,
        // Work the person stopped is not answered about, so no answer is waited for.
        Some("system") if v.get("subtype").and_then(serde_json::Value::as_str) == Some("task_notification") => {
            if v.get("status").and_then(serde_json::Value::as_str) == Some("stopped") { Kind::Other } else { Kind::Notified }
        }
        Some("result") => Kind::Result,
        _ => Kind::Other,
    }
}

impl Claude {
    /// How long the process may sit without a turn before it is closed: longer while work it started in the
    /// background runs, so its end is still answered.
    pub fn idle_close(&self, idle: std::time::Duration) -> std::time::Duration {
        if self.works_in_background() { idle.max(BACKGROUND_IDLE) } else { idle }
    }

    /// Notes from a line of the CLI what runs in the background.
    pub(super) fn note_background(&mut self, line: &str) {
        if let Some(open) = background_listed(line) {
            self.background = open;
        }
    }

    /// Waits, while no turn runs, until the agent starts answering on its own, or what it left running in the
    /// background changes. The driver then runs the answer as a turn, and `next_event` gives its events. Never ends
    /// for a driver with no process.
    pub async fn unasked(&mut self) -> Woke {
        loop {
            if self.running {
                return std::future::pending().await;
            }
            let Some(process) = self.process.as_mut() else { return std::future::pending().await };
            match process.lines.recv().await {
                Some(line) => {
                    let before = self.background.clone();
                    if self.hold_between(line) {
                        return Woke::Answer;
                    }
                    if self.background != before {
                        return Woke::Background;
                    }
                }
                None => {
                    // The process ended between turns; the next turn starts another, resuming the session.
                    tracing::warn!("claude exited between turns; starting it again at the next turn");
                    self.process = None;
                    self.between = Between::default();
                    if !std::mem::take(&mut self.background).is_empty() {
                        return Woke::Background;
                    }
                }
            }
        }
    }

    /// Takes up, before a turn is started, an answer the agent already began on its own, or waits a moment for one
    /// due because background work just ended: true when the driver now runs it, and the turn waits for it.
    pub async fn adopt_waiting(&mut self) -> bool {
        if self.running {
            return false;
        }
        loop {
            let Some(process) = self.process.as_mut() else { return false };
            let line = match self.between.notified {
                Some(at) if at + ANSWER_DUE > tokio::time::Instant::now() => match tokio::time::timeout_at(at + ANSWER_DUE, process.lines.recv()).await {
                    Ok(line) => line,
                    Err(_) => {
                        tracing::info!("claude said background work ended but did not answer about it");
                        self.between.notified = None;
                        return false;
                    }
                },
                _ => match process.lines.try_recv() {
                    Ok(line) => Some(line),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => return false,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => None,
                },
            };
            match line {
                Some(line) => {
                    if self.hold_between(line) {
                        return true;
                    }
                }
                None => {
                    self.process = None;
                    self.background.clear();
                    self.between = Between::default();
                    return false;
                }
            }
        }
    }

    /// Lets go of a turn taken up that could not be opened: the rest of its answer is skipped, and the next turn
    /// starts as usual.
    pub fn abandon_unasked(&mut self) {
        self.running = false;
        self.queue.clear();
        self.between = Between { skipping: true, ..Between::default() };
    }

    /// Whether work the agent started in the background still runs.
    pub fn works_in_background(&self) -> bool {
        !self.background.is_empty()
    }

    /// The work the agent started in the background that still runs, the oldest first.
    pub fn background(&self) -> &[BackgroundWork] {
        &self.background
    }

    /// Ends the work `id` of the background with all it started, a turn running or not. It is off the list at once: the
    /// CLI says so too, but that is read late while another agent holds the chat. The CLI does not answer about what was
    /// stopped. False when no such work runs.
    pub fn stop_background(&mut self, id: &str) -> bool {
        if id.is_empty() || !self.background.iter().any(|w| w.id == id) {
            return false;
        }
        self.send(serde_json::json!({
            "type": "control_request", "request_id": format!("stop-background-{}", uuid::Uuid::new_v4()),
            "request": { "subtype": "stop_task", "task_id": id }
        }));
        self.background.retain(|w| w.id != id);
        true
    }

    /// Asks for everything in the background to end, before the process is closed: the CLI waits for that work after
    /// its input is closed, and the shells it runs lead groups of their own, which ending the CLI's group does not reach.
    pub(super) fn stop_all_background(&mut self) {
        for id in self.background.iter().map(|w| w.id.clone()).collect::<Vec<_>>() {
            self.stop_background(&id);
        }
    }

    /// Lets go of what was read between turns as a turn of the person's starts.
    pub(super) fn forget_between(&mut self) {
        let dropped = self.between.lines.len();
        if dropped > 0 {
            tracing::info!(lines = dropped, "dropped claude output from between turns");
        }
        self.between = Between::default();
    }

    /// Keeps a line read between turns; true when it starts an answer the driver now runs.
    fn hold_between(&mut self, line: String) -> bool {
        self.note_background(&line);
        if self.between.skipping {
            self.between.skipping = kind(&line) != Kind::Result;
            return false;
        }
        match kind(&line) {
            Kind::Answer => {
                self.between.lines.push_back(line);
                self.adopt();
                true
            }
            Kind::Result => {
                self.between = Between::default();
                false
            }
            Kind::Notified => {
                self.between.notified = Some(tokio::time::Instant::now());
                self.between.lines.push_back(line);
                false
            }
            Kind::Other => {
                self.between.lines.push_back(line);
                while self.between.lines.len() > KEPT {
                    self.between.lines.pop_front();
                }
                false
            }
        }
    }

    /// Reads the lines of a turn the agent started on its own that came before it was taken up, as `next_event`
    /// does first: whoever reads further lines ahead of `next_event` reads these before them, so none is passed over
    /// and the turn's events keep their order.
    pub(crate) fn take_adopted(&mut self) {
        while let Some(line) = self.between.adopted.pop_front() {
            self.take_line(&line);
        }
    }

    fn adopt(&mut self) {
        tracing::info!("claude answers on its own between turns; taken as a turn");
        self.parser.begin_turn();
        self.running = true;
        self.stop_by = None;
        self.turn_text.clear();
        // Nothing was sent, so nothing is sent again to a process that turns out to be gone.
        self.resent = true;
        let lines = std::mem::take(&mut self.between.lines);
        self.between = Between { adopted: lines, ..Between::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_between_turns_are_told_apart() {
        assert_eq!(kind(r#"{"type":"assistant","message":{"content":[]}}"#), Kind::Answer);
        assert_eq!(kind(r#"{"type":"stream_event","event":{}}"#), Kind::Answer);
        assert_eq!(kind(r#"{"type":"assistant","parent_tool_use_id":"toolu_1","message":{"content":[]}}"#), Kind::Other);
        assert_eq!(kind(r#"{"type":"system","subtype":"task_notification","status":"completed"}"#), Kind::Notified);
        assert_eq!(kind(r#"{"type":"result","subtype":"success"}"#), Kind::Result);
        assert_eq!(kind(r#"{"type":"system","subtype":"task_notification","status":"stopped"}"#), Kind::Other);
        let listed = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"Build it","start_time":1797978660515}]}"#;
        assert_eq!(background_listed(listed), Some(vec![BackgroundWork { id: "b1".into(), what: "Build it".into(), since: Some(1797978660515) }]));
        assert_eq!(background_listed(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#), Some(vec![]));
        assert_eq!(background_listed(r#"{"type":"system","subtype":"init"}"#), None);
        for other in [r#"{"type":"system","subtype":"init"}"#, r#"{"type":"system","subtype":"task_summary"}"#, r#"{"type":"rate_limit_event"}"#, "not json"] {
            assert_eq!(kind(other), Kind::Other, "{other}");
        }
    }
}
