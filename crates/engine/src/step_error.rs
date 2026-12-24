//! Why a tool call failed, as each engine tells it, cut to the line a failed step shows under it.

use serde_json::Value;

/// The longest error line a failed step keeps: enough to say why, short enough for a line under the step.
const MOST: usize = 300;

/// A tool's error output as the line a failed step shows: its first lines that say something, on one line, cut to
/// `MOST` characters. None when it says nothing. A failed command's output, told by the status an agent puts before or
/// after it, is shown by its end: what it wrote before the error says nothing of why it failed.
pub fn step_error(text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let before = lines.clone().next().filter(|l| l.strip_prefix("Exit code ").is_some_and(|c| c.parse::<i32>().is_ok()));
    let status = match before {
        Some(_) => lines.next(),
        None if lines.clone().next_back().is_some_and(ends_a_command) => lines.next_back(),
        None => None,
    };
    if let Some(code) = status {
        let mut last: Vec<&str> = lines.rev().take(2).collect();
        last.reverse();
        let last = last.join(" ");
        let (room, long) = (MOST.saturating_sub(code.chars().count() + 1), last.chars().count());
        return Some(match long {
            0 => code.to_owned(),
            _ if long <= room => format!("{code} {last}"),
            _ => format!("{code} …{}", last.chars().skip(long + 1 - room).collect::<String>()),
        });
    }
    let joined = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).collect::<Vec<_>>().join(" ");
    if joined.is_empty() {
        return None;
    }
    if joined.chars().count() <= MOST {
        return Some(joined);
    }
    Some(joined.chars().take(MOST - 1).collect::<String>().trim_end().to_owned() + "…")
}

/// Whether the last line of a step's output says how a command ended, in brackets of its own: `[exit code 2]`.
fn ends_a_command(line: &str) -> bool {
    let said = line.strip_prefix('[').and_then(|l| l.strip_suffix(']'));
    said.is_some_and(|s| ["exit code ", "killed by signal ", "timed out after "].iter().any(|how| s.starts_with(how)) || s == "cancelled by the user")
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
    fn a_failed_commands_error_is_the_end_of_what_it_wrote() {
        let ran = "Exit code 3\nstep one\nstep two\nstep three\nerror: no such table";
        assert_eq!(step_error(ran).as_deref(), Some("Exit code 3 step three error: no such table"));
        assert_eq!(step_error("Exit code 2\nls: nope: No such file").as_deref(), Some("Exit code 2 ls: nope: No such file"));
        assert_eq!(step_error("Exit code 1").as_deref(), Some("Exit code 1"));
        // A long line before the error does not push it out.
        let long = step_error(&format!("Exit code 1\n{}\nerror: no such table", "x".repeat(1000))).unwrap();
        assert!(long.starts_with("Exit code 1 …") && long.ends_with("error: no such table"), "{long}");
        assert_eq!(long.chars().count(), 300);
    }

    #[test]
    fn a_failed_commands_status_may_stand_after_its_output() {
        let ran = |output: &str| of_acp_update(&json!({ "content": [{ "type": "content", "content": { "type": "text", "text": output } }] }));
        let said = "step one\nstep two\nstep three\npython3: can't open file 'p.py': No such file or directory\n[exit code 2]";
        assert_eq!(ran(said).as_deref(), Some("[exit code 2] step three python3: can't open file 'p.py': No such file or directory"));
        assert_eq!(ran("a\nb\nc\nd\n[timed out after 120 s and was killed]").as_deref(), Some("[timed out after 120 s and was killed] c d"));
        assert_eq!(ran("a\nb\nc\n[killed by signal 9]").as_deref(), Some("[killed by signal 9] b c"));
        assert_eq!(ran("[exit code 1]").as_deref(), Some("[exit code 1]"));
        // Another tool's words are read from the start, whatever they end with.
        assert_eq!(ran("no such row\nb\nc\n[see the docs]").as_deref(), Some("no such row b c"));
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
