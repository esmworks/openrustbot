//! The steps a bot took, put in words for a new session that is told the chat: without them it knows what the bot
//! said but not that it changed a file or ran a command.

use protocol::Part;

/// The steps a bot's message took, in a line for a new session told the chat: each tool and what it did, the most
/// recent kept when there are many.
pub(crate) fn told(parts: &[Part]) -> Option<String> {
    const MOST: usize = 12;
    let steps: Vec<String> = parts
        .iter()
        .filter_map(|p| match p {
            Part::Tool { name, title, status, .. } => {
                let failed = if *status == protocol::ToolStatus::Failed { " (failed)" } else { "" };
                Some(match title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                    Some(title) => format!("{name}: {}{failed}", crate::hub::excerpt(title, 120)),
                    None => format!("{name}{failed}"),
                })
            }
            _ => None,
        })
        .collect();
    if steps.is_empty() {
        return None;
    }
    let skipped = steps.len().saturating_sub(MOST);
    let shown = steps.into_iter().skip(skipped).collect::<Vec<_>>().join("; ");
    Some(if skipped > 0 { format!("(Steps taken, the last {MOST} of {}: {shown})", MOST + skipped) } else { format!("(Steps taken: {shown})") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_s_steps_are_told_in_one_line() {
        let tool = |name: &str, title: Option<&str>, status| Part::Tool { id: name.into(), name: name.into(), status, title: title.map(Into::into), error: None };
        let parts = [
            Part::Text { text: "Done.".into() },
            tool("Bash", Some("make test"), protocol::ToolStatus::Failed),
            tool("Edit", None, protocol::ToolStatus::Completed),
        ];
        assert_eq!(told(&parts).as_deref(), Some("(Steps taken: Bash: make test (failed); Edit)"));
        assert_eq!(told(&[Part::Text { text: "hi".into() }]), None);
        let many: Vec<Part> = (0..15).map(|i| tool(&format!("T{i}"), None, protocol::ToolStatus::Completed)).collect();
        assert!(told(&many).unwrap().starts_with("(Steps taken, the last 12 of 15: T3; "));
    }
}
