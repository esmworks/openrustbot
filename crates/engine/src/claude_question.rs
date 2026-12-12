//! Claude Code's own question tool is answered only on its own screen, which no one sees when the server runs it.

use crate::claude::{Output, reply};
use crate::Decision;
use serde_json::Value;

/// Claude Code's own question tool, which only its own screen answers: no one would see the question, so it is
/// refused with where to ask instead, the server's `ask_user` tool, which shows it to the person as a card.
pub(crate) fn own_question(v: &Value) -> Option<Output> {
    let r = v.get("request")?;
    if r.get("subtype").and_then(Value::as_str) != Some("can_use_tool") || r.get("tool_name").and_then(Value::as_str) != Some(QUESTION_TOOL) {
        return None;
    }
    let null = Value::Null;
    Some(Output::Reply(reply(v.get("request_id").unwrap_or(&null), &null, &Decision::Deny(QUESTION_ELSEWHERE.to_owned()))))
}

const QUESTION_TOOL: &str = "AskUserQuestion";

const QUESTION_ELSEWHERE: &str = "No one sees this tool's questions here. Ask with the ask_user tool of openrustbot if you have it, \
which shows the question to the person; otherwise ask in your answer, or decide yourself and say what you chose.";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_code_s_own_question_is_refused_with_where_to_ask_instead() {
        let asked = json!({ "type": "control_request", "request_id": "r1", "request": { "subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": { "questions": [] } } });
        let Some(Output::Reply(line)) = own_question(&asked) else { panic!("refused") };
        assert_eq!(line["response"]["response"]["behavior"], "deny");
        assert!(line["response"]["response"]["message"].as_str().unwrap().contains("ask_user"));
        let other = json!({ "type": "control_request", "request_id": "r2", "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": {} } });
        assert!(own_question(&other).is_none());
    }
}
