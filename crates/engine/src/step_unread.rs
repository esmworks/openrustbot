//! Whether a step of the running turn began that the driver has not handed on yet, for the restart that cuts a turn
//! only between two steps (the server's `restart_turns`). The words before a step may be read while the engine has
//! already written the step's start: the lines written so far are read into what waits to be handed on, nothing lost,
//! and looked through.

use crate::Event;
use crate::claude::Claude;
use crate::codex::Codex;

impl Claude {
    /// The CLI writes a step's start before the step's input is whole, and runs it only after, so a turn closed right
    /// after this says false is not closed in a step.
    pub fn step_begun_unread(&mut self) -> bool {
        // A turn the agent started on its own begins with lines read before it was taken up; they come first.
        self.take_adopted();
        let mut got = Vec::new();
        if let Some(process) = self.process.as_mut() {
            while let Ok(line) = process.lines.try_recv() {
                got.push(line);
            }
        }
        for line in got {
            self.take_line(&line);
        }
        self.queue.iter().any(|e| matches!(e, Event::ToolStarted { .. }))
    }
}

impl Codex {
    /// Codex tells of an item as it starts, before it runs.
    pub async fn step_begun_unread(&mut self) -> bool {
        let mut got = Vec::new();
        if let Some(process) = self.process.as_mut() {
            while let Ok(line) = process.lines.try_recv() {
                got.push(line);
            }
        }
        for line in got {
            self.feed(&line).await;
        }
        self.queue.iter().any(|e| matches!(e, Event::ToolStarted { .. }))
    }
}
