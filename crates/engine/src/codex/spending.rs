//! What a Codex turn uses. Codex adds up the tokens of a thread, so a turn's are what the total rose by. An agent it
//! starts beside the chat's works in a thread of its own, whose tokens are not in the chat's total: they are added
//! here, or a turn that handed its work over would look nearly free and pass every spending limit.

use crate::{ModelUsage, Usage};
use serde_json::Value;
use std::collections::HashMap;

/// Token counts as Codex adds them up for a thread. Input includes what was read from and written to the cache.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Totals {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
}

impl Totals {
    pub(super) fn of(v: &Value) -> Totals {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        Totals { input: n("inputTokens"), cached: n("cachedInputTokens"), cache_write: n("cacheWriteInputTokens"), output: n("outputTokens") }
    }

    fn since(self, before: Totals) -> Totals {
        Totals {
            input: self.input.saturating_sub(before.input),
            cached: self.cached.saturating_sub(before.cached),
            cache_write: self.cache_write.saturating_sub(before.cache_write),
            output: self.output.saturating_sub(before.output),
        }
    }

    /// Codex counts cached input inside `inputTokens`; here it is taken out, so the four counts do not overlap, as the
    /// other engines report them. Reasoning tokens are not added to the output: they are taken to be part of it.
    pub(super) fn on(self, model: String) -> ModelUsage {
        ModelUsage {
            model,
            input_tokens: self.input.saturating_sub(self.cached + self.cache_write),
            output_tokens: self.output,
            cache_read_tokens: self.cached,
            cache_write_tokens: self.cache_write,
            cost_usd: None,
        }
    }
}

/// The thread of an agent beside the chat's.
#[derive(Debug, Clone, Copy)]
struct Beside {
    now: Totals,
    /// The total already counted with an earlier turn.
    counted: Totals,
}

#[derive(Default)]
pub(super) struct Spending {
    /// The turn's own totals so far, and the totals before it: the last the thread had reached (its previous turn,
    /// or what Codex repeats when a thread is resumed).
    ours: Option<Totals>,
    before: Option<Totals>,
    carried: Option<Totals>,
    /// The agents beside, by thread. A process serves one chat, so every other thread it tells of is one of these. One
    /// may work on after the turn that started it: what it uses then goes with the next turn.
    beside: HashMap<String, Beside>,
    /// The model each of them runs, where the step that started it named one.
    models: HashMap<String, String>,
}

impl Spending {
    pub(super) fn turn_starts(&mut self) {
        self.ours = None;
        self.before = self.carried;
    }

    /// A new process repeats the thread's total before its first turn, and has no agents beside yet.
    pub(super) fn new_process(&mut self) {
        *self = Spending::default();
    }

    /// Takes a `thread/tokenUsage/updated`; true when the running turn has used more by it.
    pub(super) fn heard(&mut self, p: &Value, thread: Option<&str>, turn: Option<&str>) -> bool {
        let used = |which: &str| Totals::of(p.pointer(which).unwrap_or(&Value::Null));
        let total = used("/tokenUsage/total");
        let from = p["threadId"].as_str();
        if from != thread {
            let (Some(from), Some(_)) = (from, thread) else { return false };
            // A thread first heard of may have a past (an agent taken up again): only its last call is new.
            let counted = total.since(used("/tokenUsage/last"));
            self.beside.entry(from.to_owned()).or_insert(Beside { now: total, counted }).now = total;
            return turn.is_some();
        }
        if turn.is_some() && p["turnId"].as_str() == turn {
            self.ours = Some(total);
            return true;
        }
        if self.ours.is_none() {
            self.before = Some(total);
        }
        false
    }

    /// Notes which model an agent beside runs, from the step that started it.
    pub(super) fn step(&mut self, item: &Value) {
        let Some(model) = item["model"].as_str().filter(|m| !m.trim().is_empty()) else { return };
        let threads = item["receiverThreadIds"].as_array().into_iter().flatten().chain([&item["agentThreadId"]]);
        for thread in threads.filter_map(Value::as_str) {
            self.models.insert(thread.to_owned(), model.to_owned());
        }
    }

    /// The turn's tokens by model, `model` being the chat's own.
    pub(super) fn usage(&self, model: &str) -> Option<Usage> {
        let own = self.ours.map(|now| now.since(self.before.unwrap_or_default()).on(model.to_owned()));
        let beside = self.beside.iter().map(|(thread, b)| {
            b.now.since(b.counted).on(self.models.get(thread).map_or(model, String::as_str).to_owned())
        });
        let mut models: Vec<ModelUsage> = vec![];
        for used in own.into_iter().chain(beside).filter(|m| !m.is_empty()) {
            match models.iter_mut().find(|m| m.model == used.model) {
                Some(m) => {
                    m.input_tokens += used.input_tokens;
                    m.output_tokens += used.output_tokens;
                    m.cache_read_tokens += used.cache_read_tokens;
                    m.cache_write_tokens += used.cache_write_tokens;
                }
                None => models.push(used),
            }
        }
        (!models.is_empty()).then_some(Usage { models })
    }

    /// The turn's usage was told: the next turn counts from here.
    pub(super) fn turn_ended(&mut self) {
        self.carried = self.ours.or(self.carried);
        for b in self.beside.values_mut() {
            b.counted = b.now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn told(thread: &str, turn: &str, total: (u64, u64), last: (u64, u64)) -> Value {
        let t = |(input, output): (u64, u64)| json!({ "inputTokens": input, "cachedInputTokens": 0, "outputTokens": output });
        json!({ "threadId": thread, "turnId": turn, "tokenUsage": { "total": t(total), "last": t(last) } })
    }

    fn used(s: &Spending) -> Vec<(String, u64, u64)> {
        let mut all: Vec<_> = s.usage("big").into_iter().flat_map(|u| u.models).map(|m| (m.model, m.input_tokens, m.output_tokens)).collect();
        all.sort();
        all
    }

    #[test]
    fn an_agent_beside_is_counted_once_under_its_own_model_and_what_it_does_later_with_the_next_turn() {
        let mut s = Spending::default();
        s.turn_starts();
        assert!(s.heard(&told("chat", "t1", (100, 10), (100, 10)), Some("chat"), Some("t1")));
        // Its tokens may be told before the step that started it is.
        assert!(s.heard(&told("sub", "x", (40, 4), (40, 4)), Some("chat"), Some("t1")));
        assert_eq!(used(&s), [("big".into(), 140, 14)], "with no model known it counts as the chat's");
        s.step(&json!({ "type": "collabAgentToolCall", "model": "small", "receiverThreadIds": ["sub"] }));
        assert!(s.heard(&told("sub", "x", (70, 7), (30, 3)), Some("chat"), Some("t1")));
        assert_eq!(used(&s), [("big".into(), 100, 10), ("small".into(), 70, 7)]);
        s.turn_ended();

        s.turn_starts();
        assert!(s.usage("big").is_none(), "nothing is counted twice");
        assert!(!s.heard(&told("sub", "x", (90, 9), (20, 2)), Some("chat"), None), "between turns there is none to tell");
        assert_eq!(used(&s), [("small".into(), 20, 2)]);
    }

    #[test]
    fn an_agent_taken_up_again_brings_only_what_it_uses_now() {
        let mut s = Spending::default();
        s.turn_starts();
        s.heard(&told("old", "x", (5_000, 500), (50, 5)), Some("chat"), Some("t1"));
        assert_eq!(used(&s), [("big".into(), 50, 5)]);
        s.new_process();
        assert!(s.usage("big").is_none());
    }
}
