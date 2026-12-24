//! Why a tool call failed, as each engine tells it, cut to the line a failed step shows under it.

use serde_json::Value;

/// The longest error line a failed step keeps: enough to say why, short enough for a line under the step.
const MOST: usize = 300;

/// A tool's error output as the line a failed step shows: its first lines that say something, on one line, cut to
/// `MOST` characters. None when it says nothing.
pub fn step_error(text: &str) -> Option<String> {
    let joined = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).collect::<Vec<_>>().join(" ");
    if joined.is_empty() {
        return None;
    }
    if joined.chars().count() <= MOST {
        return Some(joined);
    }
    Some(joined.chars().take(MOST - 1).collect::<String>().trim_end().to_owned() + "…")
}

/// A failed tool's answer: its content, given as a string or as text blocks.
pub(crate) fn of_result_content(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => step_error(s),
        Value::Array(blocks) => step_error(&blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("text")).filter_map(|b| b.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")),
        _ => None,
    }
}

/// A finished Codex item that failed: the error its tool gave, or what a command wrote last with its exit code. A
/// tool server's own answer that says it failed comes as the call's result, and `error` is only for a call that got
/// no answer.
pub(crate) fn of_codex_item(item: &Value) -> Option<String> {
    let error = item.get("error");
    let said = error.and_then(|e| e.get("message")).and_then(Value::as_str).or(error.and_then(Value::as_str));
    if let Some(error) = said.and_then(step_error).or_else(|| item.pointer("/result/content").and_then(of_result_content)) {
        return Some(error);
    }
    if item.get("status").and_then(Value::as_str) == Some("declined") {
        return None;
    }
    let output = item.get("aggregatedOutput").and_then(Value::as_str).unwrap_or_default();
    // A command's error is at the end of what it wrote.
    let mut last: Vec<&str> = output.lines().map(str::trim).filter(|l| !l.is_empty()).rev().take(3).collect();
    last.reverse();
    match (step_error(&last.join("\n")), item.get("exitCode").and_then(Value::as_i64)) {
        (Some(words), Some(code)) => step_error(&format!("exit {code}: {words}")),
        (Some(words), None) => Some(words),
        (None, Some(code)) => Some(format!("exit {code}")),
        (None, None) => None,
    }
}

/// An agent's update that ends a step as failed: the words it carries.
pub(crate) fn of_acp_update(u: &Value) -> Option<String> {
    let words: Vec<&str> = u.get("content").and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.pointer("/content/text").and_then(Value::as_str)).collect();
    step_error(&words.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_failed_steps_error_is_its_first_lines_on_one_line_and_short() {
        assert_eq!(step_error("\n  Error: no such file\n\n  at line 3\n  more\n  even more"), Some("Error: no such file at line 3 more".into()));
        assert_eq!(step_error(" \n "), None);
        let long = step_error(&"x".repeat(1000)).unwrap();
        assert_eq!(long.chars().count(), 300);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn a_failed_codex_item_says_why_in_its_error_or_its_last_output() {
        assert_eq!(of_codex_item(&json!({ "status": "failed", "error": { "message": "tool timed out" } })).as_deref(), Some("tool timed out"));
        let answered = json!({ "status": "failed", "error": null, "result": { "content": [{ "type": "text", "text": "dateFrom is not a date" }] } });
        assert_eq!(of_codex_item(&answered).as_deref(), Some("dateFrom is not a date"));
        let ran = json!({ "status": "failed", "exitCode": 1, "aggregatedOutput": "a\nb\nc\nd\nerror: build failed\n" });
        assert_eq!(of_codex_item(&ran).as_deref(), Some("exit 1: c d error: build failed"));
        assert_eq!(of_codex_item(&json!({ "status": "failed", "exitCode": 127 })).as_deref(), Some("exit 127"));
        assert_eq!(of_codex_item(&json!({ "status": "declined" })), None);
    }
}
