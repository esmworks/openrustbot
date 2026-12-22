//! An agent going round in circles without failing: the same call with the same input, worked and made again with
//! nothing in between. Each answer is the one it already has, and each call spends the person's tokens, so it is told
//! so. It is only told, never stopped: a call that works may be how it waits for something to change.

use std::collections::HashMap;

/// How many times in a row the same call was made when the agent is told, each time once.
const TOLD_AT: [u32; 3] = [3, 5, 8];

/// Words in the names of tools that are called again unchanged as they are meant to be: to wait for something, or to
/// act on a page or a screen once more (the next page, the same key).
const MEANT_AGAIN: [&str; 7] = ["wait", "job", "output", "status", "browser_", "screen", "sleep"];

/// `run_tool` runs any of the server's tools for an agent given them that way, and does not say here which one it ran.
fn meant_again(tool: &str) -> bool {
    let bare = tool.rsplit("__").next().unwrap_or(tool).to_lowercase();
    bare == "run_tool" || MEANT_AGAIN.iter().any(|w| bare.contains(w)) || bare.starts_with("computer_") && !matches!(bare.as_str(), "computer_run" | "computer_read_file")
}

/// The same call made back to back, counted across a turn. Calls sent together, before the agent could read any of
/// their answers, are one.
#[derive(Default)]
pub(crate) struct Repeats {
    /// Each running call's tool, what it was asked, and how many calls had ended when it started.
    open: HashMap<String, (String, Option<u64>, u64)>,
    last: Option<(String, u64)>,
    count: u32,
    ended: u64,
    /// `ended` when the last counted call ended.
    counted_at: u64,
}

impl Repeats {
    pub(crate) fn started(&mut self, id: &str, tool: &str) {
        self.open.insert(id.to_owned(), (tool.to_owned(), None, self.ended));
    }

    pub(crate) fn asked(&mut self, id: &str, digest: u64) {
        if let Some((_, asked, _)) = self.open.get_mut(id) {
            *asked = Some(digest);
        }
    }

    /// Notes that call `id` ended; the words for the agent when it has made this call too many times in a row.
    pub(crate) fn ended(&mut self, id: &str, failed: bool) -> Option<String> {
        let (tool, asked, started_at) = self.open.remove(id)?;
        self.ended += 1;
        let step = asked.filter(|_| !failed && !meant_again(&tool)).map(|digest| (tool, digest));
        let Some(step) = step else {
            // Another step, a failure (counted by itself) or one whose input is not known: what came before is over.
            (self.last, self.count) = (None, 0);
            return None;
        };
        if self.last.as_ref() == Some(&step) {
            if started_at < self.counted_at {
                return None;
            }
            self.count += 1;
        } else {
            self.count = 1;
        }
        self.counted_at = self.ended;
        let said = TOLD_AT.contains(&self.count).then(|| {
            format!(
                "You have made the same call ({}) with the same input {} times in a row, and it worked each time: use the answer you have. If you wait for something to change, wait longer in one step; otherwise go on with the next step, or answer the person.",
                step.0, self.count
            )
        });
        self.last = Some(step);
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(r: &mut Repeats, id: &str, tool: &str, digest: Option<u64>, failed: bool) -> bool {
        r.started(id, tool);
        if let Some(d) = digest {
            r.asked(id, d);
        }
        r.ended(id, failed).is_some()
    }

    #[test]
    fn the_same_call_made_again_and_again_is_told_at_three_five_and_eight() {
        let mut r = Repeats::default();
        let told: Vec<u32> = (1..=10).filter(|i| call(&mut r, &i.to_string(), "Read", Some(1), false)).collect();
        assert_eq!(told, [3, 5, 8]);
    }

    #[test]
    fn another_step_another_input_or_a_failure_in_between_starts_again() {
        for between in [("Edit", Some(1), false), ("Read", Some(2), false), ("Read", Some(1), true), ("Read", None, false)] {
            let mut r = Repeats::default();
            for i in 0..2 {
                assert!(!call(&mut r, &format!("a{i}"), "Read", Some(1), false));
            }
            assert!(!call(&mut r, "b", between.0, between.1, between.2));
            for i in 0..2 {
                assert!(!call(&mut r, &format!("c{i}"), "Read", Some(1), false), "{between:?}");
            }
        }
    }

    #[test]
    fn calls_sent_together_are_one_and_tools_made_to_be_called_again_are_let_be() {
        let mut r = Repeats::default();
        for i in 0..6 {
            r.started(&i.to_string(), "Read");
            r.asked(&i.to_string(), 1);
        }
        assert!((0..6).all(|i| r.ended(&i.to_string(), false).is_none()));
        for tool in ["mcp__openrustbot__computer_job", "mcp__openrustbot__wait_for_card", "mcp__openrustbot__browser_press", "BashOutput", "mcp__openrustbot__computer_key", "mcp__openrustbot__run_tool"] {
            let mut r = Repeats::default();
            assert!((0..9).all(|i| !call(&mut r, &i.to_string(), tool, Some(1), false)), "{tool}");
        }
        assert!(!meant_again("mcp__openrustbot__computer_run") && !meant_again("Bash"));
    }
}
