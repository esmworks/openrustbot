//! What a turn used, from the totals a `result` line carries. They run on over the turns of a process, so a turn's
//! share is what they rose by. Over the processes of one session the CLI's versions differ: older ones count each
//! process from zero, newer ones take the session's totals up again when it is resumed. Read as counted from zero,
//! the first turn after every restart (an idle process closed, a setting changed, a new version of the server) was
//! charged with all the session had ever used. So the first result of a resumed process is held against the calls the
//! turn is known to have made, and against the last totals read. Those are kept in a file beside the chat's other private
//! ones: the calls alone leave out most of what sub-agents wrote, and a server that started since would have only them.

use crate::{ChatSetup, ModelUsage, Usage};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

const FILE: &str = "claude-totals.json";

#[derive(Default)]
pub(super) struct Totals {
    /// The last totals read, by model.
    read: HashMap<String, ModelUsage>,
    /// The next result is the first of a process that resumed its session.
    resumed: bool,
    /// The file the last totals are kept in, and the session they are of.
    kept_in: Option<(PathBuf, String)>,
}

/// What went into the model, which each call tells exactly; its output is told only in part.
fn taken_in(m: &ModelUsage) -> u64 {
    m.input_tokens + m.cache_read_tokens + m.cache_write_tokens
}

/// What the totals rose by, or none when any of them fell: they were counted from zero in between.
fn risen(now: &ModelUsage, before: &ModelUsage) -> Option<ModelUsage> {
    let (cost, cost_before) = (now.cost_usd.unwrap_or(0.0), before.cost_usd.unwrap_or(0.0));
    if cost < cost_before - 1e-9 {
        return None;
    }
    Some(ModelUsage {
        model: now.model.clone(),
        input_tokens: now.input_tokens.checked_sub(before.input_tokens)?,
        output_tokens: now.output_tokens.checked_sub(before.output_tokens)?,
        cache_read_tokens: now.cache_read_tokens.checked_sub(before.cache_read_tokens)?,
        cache_write_tokens: now.cache_write_tokens.checked_sub(before.cache_write_tokens)?,
        cost_usd: now.cost_usd.map(|c| (c - cost_before).max(0.0)),
    })
}

impl Totals {
    /// A process starts, taking a session up again or beginning one.
    pub(super) fn new_process(&mut self, resumes: bool) {
        self.resumed = resumes;
        if !resumes {
            self.read.clear();
        }
    }

    /// A process starts for the chat of `setup`: its totals are kept in the chat's private folder, and those kept there
    /// are taken up where none were read here. A file that cannot be read, or is of another session, holds none.
    pub(super) fn process_of(&mut self, setup: &ChatSetup) {
        let (file, session) = (setup.private_dir.join(FILE), &setup.session_id);
        if self.read.is_empty()
            && let Some(kept) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            && kept.get("session").and_then(Value::as_str) == Some(session)
        {
            self.read = kept.get("models").and_then(Value::as_object).into_iter().flatten().map(|(model, t)| (model.clone(), of(model, t))).collect();
        }
        self.kept_in = Some((file, session.clone()));
        self.new_process(setup.resume);
    }

    fn keep(&self) {
        let Some((file, session)) = &self.kept_in else { return };
        let told = |m: &ModelUsage| {
            json!({
                "inputTokens": m.input_tokens, "outputTokens": m.output_tokens, "cacheReadInputTokens": m.cache_read_tokens,
                "cacheCreationInputTokens": m.cache_write_tokens, "costUSD": m.cost_usd,
            })
        };
        let models: serde_json::Map<String, Value> = self.read.iter().map(|(model, m)| (model.clone(), told(m))).collect();
        if let Err(e) = std::fs::write(file, json!({ "session": session, "models": models }).to_string()) {
            tracing::warn!("a session's totals could not be kept: {e}");
        }
    }

    /// The turn's share of the totals in the `result` line `v`; `calls` is what each of its model calls told it used.
    pub(super) fn share<'a>(&mut self, v: &Value, calls: impl Iterator<Item = &'a ModelUsage>) -> Option<Usage> {
        let totals = v["modelUsage"].as_object()?;
        let resumed = std::mem::take(&mut self.resumed);
        let calls = if resumed { by_model(calls) } else { vec![] };
        let calls = as_in_totals(calls, totals);
        let main = calls.iter().max_by_key(|m| taken_in(m)).map(|m| m.model.clone());
        let mut models = vec![];
        for (model, t) in totals {
            let now = of(model, t);
            let before = self.read.insert(model.clone(), now.clone());
            let rise = before.as_ref().and_then(|b| risen(&now, b));
            let share = if resumed {
                let made = calls.iter().find(|m| m.model == *model);
                let output = v.pointer("/usage/output_tokens").and_then(Value::as_u64).filter(|_| main.as_ref() == Some(model)).unwrap_or(0);
                first_after_resuming(now, rise, made, output)
            } else {
                Some(rise.unwrap_or(now))
            };
            models.extend(share.filter(|s| !s.is_empty()));
        }
        self.keep();
        (!models.is_empty()).then_some(Usage { models })
    }
}

/// A model's totals as the CLI writes them.
fn of(model: &str, t: &Value) -> ModelUsage {
    let n = |k: &str| t[k].as_u64().unwrap_or(0);
    ModelUsage {
        model: model.to_owned(),
        input_tokens: n("inputTokens"),
        output_tokens: n("outputTokens"),
        cache_read_tokens: n("cacheReadInputTokens"),
        cache_write_tokens: n("cacheCreationInputTokens"),
        cost_usd: t["costUSD"].as_f64(),
    }
}

/// The share of a resumed process's first turn. Its totals `now` hold the turn alone or the whole session; `rise` is
/// what they rose by since they were last read here, `made` what the turn's calls told, `output` what the result says
/// the turn wrote.
fn first_after_resuming(now: ModelUsage, rise: Option<ModelUsage>, made: Option<&ModelUsage>, output: u64) -> Option<ModelUsage> {
    let known = made.map_or(0, taken_in);
    let off = |m: &ModelUsage| taken_in(m).abs_diff(known);
    if let Some(rise) = rise {
        return Some(if off(&now) < off(&rise) { now } else { rise });
    }
    // Calls the CLI makes beside the turn's own are in the totals too, and are small.
    const BESIDE: u64 = 5_000;
    if taken_in(&now) <= known + known / 10 + BESIDE {
        return Some(now);
    }
    // The session's past is in the totals and was never read here: the turn is what its calls told, which the server
    // prices from its list.
    made.map(|m| ModelUsage { output_tokens: m.output_tokens.max(output), cost_usd: None, ..m.clone() })
}

/// `calls` under the names `totals` gives their models. The totals may name one with its variant, as in the `[1m]` of a
/// longer context window, where the calls themselves do not.
fn as_in_totals(mut calls: Vec<ModelUsage>, totals: &serde_json::Map<String, Value>) -> Vec<ModelUsage> {
    fn bare(model: &str) -> &str {
        model.split('[').next().unwrap_or(model)
    }
    for call in calls.iter_mut().filter(|c| !totals.contains_key(&c.model)) {
        if let Some(named) = totals.keys().find(|t| bare(t) == bare(&call.model)) {
            call.model.clone_from(named);
        }
    }
    calls
}

/// The calls of a turn added up by model.
pub(super) fn by_model<'a>(calls: impl Iterator<Item = &'a ModelUsage>) -> Vec<ModelUsage> {
    let mut models: Vec<ModelUsage> = vec![];
    for c in calls {
        match models.iter_mut().find(|m| m.model == c.model) {
            Some(m) => {
                m.input_tokens += c.input_tokens;
                m.output_tokens += c.output_tokens;
                m.cache_read_tokens += c.cache_read_tokens;
                m.cache_write_tokens += c.cache_write_tokens;
            }
            None => models.push(c.clone()),
        }
    }
    models.sort_by(|a, b| a.model.cmp(&b.model));
    models
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A result whose totals are (written to the cache, read from it, output, cost), of a turn that wrote `out`.
    fn result(total: (u64, u64, u64, f64), out: u64) -> Value {
        json!({ "usage": { "output_tokens": out }, "modelUsage": { "m": { "inputTokens": 0, "cacheCreationInputTokens": total.0, "cacheReadInputTokens": total.1, "outputTokens": total.2, "costUSD": total.3 } } })
    }

    fn call(write: u64, read: u64) -> ModelUsage {
        ModelUsage { model: "m".into(), input_tokens: 0, output_tokens: 8, cache_read_tokens: read, cache_write_tokens: write, cost_usd: None }
    }

    fn share(t: &mut Totals, v: Value, calls: &[ModelUsage]) -> (u64, u64, u64, Option<f64>) {
        let u = t.share(&v, calls.iter()).unwrap().models.remove(0);
        (u.cache_write_tokens, u.cache_read_tokens, u.output_tokens, u.cost_usd)
    }

    /// The totals of three one-turn processes of one session, as the CLI told them.
    #[test]
    fn a_session_taken_up_again_is_charged_only_for_the_turn() {
        let mut t = Totals::default();
        t.new_process(false);
        assert_eq!(share(&mut t, result((60_954, 0, 198, 0.5), 198), &[call(60_954, 0)]), (60_954, 0, 198, Some(0.5)));
        t.new_process(true);
        assert_eq!(share(&mut t, result((61_183, 60_954, 317, 0.75), 119), &[call(229, 60_954)]), (229, 60_954, 119, Some(0.25)));
        // A server started since has read none of the totals before.
        let mut t = Totals::default();
        t.new_process(true);
        assert_eq!(share(&mut t, result((61_333, 122_137, 529, 1.0), 212), &[call(150, 61_183)]), (150, 61_183, 212, None));
        // And within the process they rise as ever.
        assert_eq!(share(&mut t, result((61_433, 183_470, 539, 1.25), 10), &[call(100, 61_333)]), (100, 61_333, 10, Some(0.25)));
    }

    /// What a sub-agent wrote is in the totals and not in the calls: 2 000 of the turn's 2 212 here.
    #[test]
    fn a_server_started_since_counts_what_the_turns_sub_agents_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let chat = |session: &str, resume: bool| ChatSetup { private_dir: dir.path().into(), session_id: session.into(), resume, ..Default::default() };
        let mut t = Totals::default();
        t.process_of(&chat("s1", false));
        share(&mut t, result((61_183, 60_954, 317, 0.75), 317), &[call(61_183, 60_954)]);

        let after = result((61_333, 122_137, 2_529, 1.0), 212);
        let mut t = Totals::default();
        t.process_of(&chat("s1", true));
        assert_eq!(share(&mut t, after.clone(), &[call(150, 61_183)]), (150, 61_183, 2_212, Some(0.25)));
        // Another session's totals say nothing of this one.
        let mut t = Totals::default();
        t.process_of(&chat("s2", true));
        assert_eq!(share(&mut t, after, &[call(150, 61_183)]), (150, 61_183, 212, None));
    }

    #[test]
    fn a_version_that_counts_each_process_from_zero_is_read_as_such() {
        let mut t = Totals::default();
        t.new_process(false);
        share(&mut t, result((100, 0, 1, 0.1), 1), &[call(100, 0)]);
        t.new_process(true);
        // Larger than the totals before in every count, and yet the turn's alone.
        assert_eq!(share(&mut t, result((60_000, 9_000, 50, 0.5), 50), &[call(60_000, 9_000)]), (60_000, 9_000, 50, Some(0.5)));
        let mut t = Totals::default();
        t.new_process(true);
        assert_eq!(share(&mut t, result((60_000, 9_000, 50, 0.5), 50), &[call(60_000, 9_000)]), (60_000, 9_000, 50, Some(0.5)));
    }

    #[test]
    fn a_model_the_totals_name_with_its_variant_is_the_one_the_calls_name_without() {
        let mut t = Totals::default();
        t.new_process(true);
        let mut v = result((61_333, 122_137, 529, 1.0), 212);
        let of_m = v["modelUsage"]["m"].take();
        v["modelUsage"] = json!({ "m[1m]": of_m });
        assert_eq!(share(&mut t, v, &[call(150, 61_183)]), (150, 61_183, 212, None));
    }

    #[test]
    fn a_model_the_turn_did_not_call_brings_none_of_the_sessions_past() {
        let mut t = Totals::default();
        t.new_process(true);
        assert!(t.share(&result((90_000, 90_000, 500, 1.0), 20), [].iter()).is_none());
    }
}
