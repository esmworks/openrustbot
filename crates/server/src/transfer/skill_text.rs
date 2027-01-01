//! A skill's `SKILL.md` as others write it: its header is YAML, where a description often runs over several lines. The
//! server's own reader takes one line, as the server writes it, so a skill is read here and written anew.

/// The name, the description and the body; the name and description are empty when the header lacks them.
pub fn read(text: &str) -> (String, String, String) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).replace("\r\n", "\n");
    let Some((header, body)) = text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---")) else {
        return (String::new(), String::new(), text.trim().to_owned());
    };
    // What follows the closing line's dashes belongs to that line.
    let body = body.split_once('\n').map_or("", |(_, b)| b).trim().to_owned();
    (field(header, "name"), field(header, "description"), body)
}

/// A top-level field's value on one line.
fn field(header: &str, key: &str) -> String {
    let mut lines = header.lines();
    let Some(first) = lines.by_ref().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')) else { return String::new() };
    // The lines that go on with it are indented, or empty between two that are.
    let rest: Vec<&str> = lines.take_while(|l| l.trim().is_empty() || l.starts_with([' ', '\t'])).map(str::trim).collect();
    let first = first.trim();
    // `>` and `|` only say how the lines below are joined; here they all become one.
    let first = if first.starts_with(['>', '|']) { "" } else { first };
    let joined = std::iter::once(first).chain(rest).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    unquoted(&joined)
}

fn unquoted(v: &str) -> String {
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        return serde_json::from_str(v).unwrap_or_else(|_| v.trim_matches('"').to_owned());
    }
    match v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => v.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_over_several_lines_is_read_whole() {
        let text = "---\nname: rapor\ndescription: >-\n  Haftalık raporu\n  yazar.\n\n  Cuma günü.\nlicense: MIT\n---\n\n# Adımlar\n---\nson\n";
        assert_eq!(read(text), ("rapor".into(), "Haftalık raporu yazar. Cuma günü.".into(), "# Adımlar\n---\nson".into()));
        let text = "---\r\ndescription: 'It''s a\r\n  report'\r\nname: \"a \\\"b\\\"\"\r\n---\r\nx";
        assert_eq!(read(text), ("a \"b\"".into(), "It's a report".into(), "x".into()));
    }

    #[test]
    fn a_skill_without_a_header_is_all_body() {
        assert_eq!(read("Only steps\n"), (String::new(), String::new(), "Only steps".into()));
    }
}
