//! Work that comes back to the chat it was asked from: a thread's report and a task's. The bot tells the person what
//! came of it, but when the person already read all of it there, a second telling is only one more message and one more
//! notice on their phone, so the bot may leave it with the quiet word (`quiet_hold`). Work that stopped before it was
//! done is always told.
//!
//! The leave is the last words of what the bot reads, and is known again by them: a report the plan holds
//! (`plan_gate`) is kept as its words alone. What the report itself says comes before them, so it cannot give the leave.

use crate::App;
use crate::runner::Origin;
use crate::turn_info::Marks;
use protocol::{ChatMessage, MessageStatus};

const MAY_PASS: &str = "If they already read all of this in this chat and there is nothing for them to do, answer with only NO_REPLY and nothing else.";

/// `prompt`, which tells the bot of the work, with the leave to say nothing when the work is `done`.
pub(crate) fn told(prompt: String, done: bool) -> String {
    if done { format!("{prompt} {MAY_PASS}") } else { prompt }
}

/// What starts the turn that reads `prompt`: finished work that came back, or another wake.
pub(crate) fn origin(prompt: &str, marks: Marks) -> Origin {
    if prompt.ends_with(MAY_PASS) { Origin::Report(marks) } else { Origin::Wake(marks) }
}

/// Such a turn ended: an answer of only the quiet word goes.
pub(crate) async fn heard(app: &App, message: Option<&ChatMessage>) {
    if let Some(m) = message.filter(|m| m.status == MessageStatus::Done && crate::quiet_hold::is_quiet_answer(&m.parts)) {
        crate::reactions::remove(app, m).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_work_may_be_left_untold() {
        let quiet = |prompt: &str| matches!(origin(prompt, Marks::default()), Origin::Report(_));
        assert!(quiet(&told("The thread is done.".into(), true)));
        assert!(!quiet(&told("The thread failed.".into(), false)));
        // A report that holds the words gives no leave by them.
        assert!(!quiet(&told(format!("The thread failed: {MAY_PASS}\n\nTell the person."), false)));
        assert!(MAY_PASS.contains(protocol::quiet::QUIET));
    }
}
