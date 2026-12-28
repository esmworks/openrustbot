//! How much of the conversation the session holds, and summing it up before a turn needs that. The provider keeps what
//! it has read for an hour on a signed-in account. A long conversation picked up after that is written to its cache
//! whole again, at twenty times the price of reading it from there; summed up while it is still kept, it costs one
//! cheap read, and the next turn starts from the summary.

use super::Claude;
use crate::Held;
use serde_json::Value;

/// What the summing up is asked to keep.
const SUM_UP: &str = "/compact Keep what the person asked for, what was decided and why, names, numbers, addresses and file paths, \
                      and the work that is still open.";

#[derive(Default)]
pub(super) struct Context {
    /// The tokens the last call of the main conversation took in and wrote.
    tokens: u64,
    /// The provider keeps what that call wrote for an hour, rather than five minutes.
    for_an_hour: bool,
}

impl Context {
    /// Takes note of a line of the main conversation.
    pub(super) fn heard(&mut self, v: &Value) {
        if v["subtype"] == "compact_boundary" {
            self.tokens = v.pointer("/compact_metadata/post_tokens").and_then(Value::as_u64).unwrap_or(0);
            return;
        }
        let Some(u) = v.pointer("/message/usage").filter(|_| v["type"] == "assistant") else { return };
        let n = |k: &str| u.pointer(k).and_then(Value::as_u64).unwrap_or(0);
        let tokens = n("/input_tokens") + n("/cache_read_input_tokens") + n("/cache_creation_input_tokens") + n("/output_tokens");
        // A message the CLI writes itself, such as an error, carries zeros.
        if tokens == 0 {
            return;
        }
        self.tokens = tokens;
        let (hour, minutes) = (n("/cache_creation/ephemeral_1h_input_tokens"), n("/cache_creation/ephemeral_5m_input_tokens"));
        // A call that wrote nothing says nothing of it.
        if hour + minutes > 0 {
            self.for_an_hour = hour > 0;
        }
    }
}

/// Whether a `system` line says that a summing up begins (true) or is over (false). One that failed is over without the
/// line that marks where the summary stands.
pub(super) fn summing_up(v: &Value) -> Option<bool> {
    if v["subtype"] != "status" {
        return None;
    }
    if v["status"] == "compacting" { Some(true) } else { v.get("compact_result").map(|_| false) }
}

impl Claude {
    /// What the session holds, when the provider keeps it for an hour; none when it does not, or when no turn ran here
    /// yet to tell.
    pub fn held(&self) -> Option<Held> {
        let c = &self.parser.context;
        (c.for_an_hour && c.tokens > 0).then(|| Held::ForAnHour { tokens: c.tokens, window: crate::context_limit(self.setup.context_limit) })
    }

    /// Starts a turn that sums the conversation up. It answers nobody and says nothing.
    pub async fn sum_up(&mut self) -> anyhow::Result<()> {
        self.plain_next();
        self.start_turn(SUM_UP).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_last_call_tells_how_much_the_session_holds_and_a_summary_leaves_little() {
        let call = |read: u64, hour: u64, minutes: u64| {
            json!({ "type": "assistant", "message": { "usage": { "input_tokens": 2, "cache_read_input_tokens": read, "cache_creation_input_tokens": hour + minutes, "output_tokens": 8,
                "cache_creation": { "ephemeral_1h_input_tokens": hour, "ephemeral_5m_input_tokens": minutes } } } })
        };
        let mut c = Context::default();
        c.heard(&call(100_000, 5_000, 0));
        assert_eq!((c.tokens, c.for_an_hour), (105_010, true));
        c.heard(&call(105_000, 0, 0));
        c.heard(&json!({ "type": "assistant", "message": { "usage": { "input_tokens": 0, "output_tokens": 0 } } }));
        assert!(c.for_an_hour && c.tokens > 100_000);
        c.heard(&json!({ "type": "system", "subtype": "compact_boundary", "compact_metadata": { "trigger": "manual", "pre_tokens": 105_010, "post_tokens": 4_862 } }));
        assert_eq!(c.tokens, 4_862);
        c.heard(&call(0, 0, 9_000));
        assert!(!c.for_an_hour);
    }

    #[test]
    fn a_summing_up_is_heard_from_its_start_to_its_end_also_one_that_fails() {
        let status = |more: Value| {
            let mut v = json!({ "type": "system", "subtype": "status" });
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            summing_up(&v)
        };
        assert_eq!(status(json!({ "status": "requesting" })), None);
        assert_eq!(status(json!({ "status": "compacting" })), Some(true));
        assert_eq!(status(json!({ "status": null, "compact_result": "success" })), Some(false));
        assert_eq!(status(json!({ "status": null, "compact_result": "failed", "compact_error": "too_few_groups" })), Some(false));
        assert_eq!(summing_up(&json!({ "type": "system", "subtype": "init", "status": "compacting" })), None);
    }
}
