//! The shape of a skill a bot proposes, and whether it repeats one the bot has. A skill written as a few steps, the
//! traps met on the way and one check that the work came out right is one a bot can follow next time; a free text
//! tends to retell the conversation. And a bot that proposes the same work again under a new name leaves the person
//! two skills that disagree, so a proposal close to an existing skill is refused unless the bot says it is a
//! different task, or proposes it as an update of that skill.

use crate::search::fold;
use serde_json::Value;
use std::collections::BTreeSet;

pub const STEPS_MAX: usize = 8;
pub const PITFALLS_MAX: usize = 5;
/// Characters of one step, one pitfall, or the check.
pub const ITEM_MAX: usize = 600;

/// The body of a proposed skill from what was given: `steps` (with `pitfalls` and `check`) built into Markdown, a
/// `body` before them as their opening words; or a `body` alone. The reason it cannot be built is for the bot.
pub fn body_of(given: &Value) -> Result<String, String> {
    let body = given.get("body").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    let steps = items(given, "steps")?;
    let pitfalls = items(given, "pitfalls")?;
    let check = given.get("check").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty());
    if steps.is_empty() {
        if !pitfalls.is_empty() || check.is_some() {
            return Err("pitfalls and check go with steps: give the steps too".into());
        }
        if body.is_empty() {
            return Err("give the steps (at most 8), or a body".into());
        }
        return Ok(body.to_owned());
    }
    if steps.len() > STEPS_MAX {
        return Err(format!("at most {STEPS_MAX} steps: join the small ones, or leave out what the bot does anyway"));
    }
    if pitfalls.len() > PITFALLS_MAX {
        return Err(format!("at most {PITFALLS_MAX} pitfalls: keep the ones that went wrong or nearly did"));
    }
    if check.is_some_and(|c| c.chars().count() > ITEM_MAX) {
        return Err(format!("the check is at most {ITEM_MAX} characters"));
    }
    let mut out = String::new();
    if !body.is_empty() {
        out.push_str(body);
        out.push_str("\n\n");
    }
    out.push_str("## Steps\n\n");
    for (n, step) in steps.iter().enumerate() {
        out.push_str(&format!("{}. {}\n", n + 1, one_line(step)));
    }
    if !pitfalls.is_empty() {
        out.push_str("\n## Pitfalls\n\n");
        for p in &pitfalls {
            out.push_str(&format!("- {}\n", one_line(p)));
        }
    }
    if let Some(check) = check {
        out.push_str(&format!("\n## Check\n\n{}\n", one_line(check)));
    }
    Ok(out.trim_end().to_owned())
}

/// The non-empty strings of a list field, each checked for length.
fn items(given: &Value, key: &str) -> Result<Vec<String>, String> {
    let Some(list) = given.get(key) else { return Ok(vec![]) };
    if list.is_null() {
        return Ok(vec![]);
    }
    let Some(list) = list.as_array() else { return Err(format!("{key} is a list of strings")) };
    let mut out = vec![];
    for item in list {
        let Some(text) = item.as_str() else { return Err(format!("{key} is a list of strings")) };
        let text = text.trim();
        if text.chars().count() > ITEM_MAX {
            return Err(format!("each of {key} is at most {ITEM_MAX} characters"));
        }
        if !text.is_empty() {
            out.push(text.to_owned());
        }
    }
    Ok(out)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words of a name that say what the skill is about, not how it is put.
const PLAIN: &[&str] = &["the", "and", "for", "with", "how", "skill", "new", "make", "get", "run", "use", "do"];

fn name_words(name: &str) -> BTreeSet<String> {
    name.split('-').filter(|w| w.len() >= 3 && !PLAIN.contains(w)).map(str::to_owned).collect()
}

fn description_words(description: &str) -> BTreeSet<String> {
    fold(description).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(str::to_owned).collect()
}

/// The first of `others` (name, description) that a new skill named `name`, used `description`, seems to repeat:
/// two words of the name in common, or most of the words saying when to use it.
pub fn repeats<'a>(name: &str, description: &str, others: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<&'a str> {
    let (mine, said) = (name_words(name), description_words(description));
    others.into_iter().find_map(|(other, their)| {
        if other == name {
            return None;
        }
        let names = mine.intersection(&name_words(other)).count() >= 2;
        let theirs = description_words(their);
        let shared = said.intersection(&theirs).count();
        let all = said.union(&theirs).count();
        let descriptions = said.len() >= 3 && theirs.len() >= 3 && shared * 5 >= all * 3;
        (names || descriptions).then_some(other)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steps_pitfalls_and_a_check_become_sections() {
        let body = body_of(&json!({
            "body": "For the Friday report.",
            "steps": ["Collect the week's notes.", "  Write   a short report. "],
            "pitfalls": ["The sales sheet has a hidden tab."],
            "check": "The totals match the sheet."
        }))
        .unwrap();
        assert_eq!(
            body,
            "For the Friday report.\n\n## Steps\n\n1. Collect the week's notes.\n2. Write a short report.\n\n## Pitfalls\n\n- The sales sheet has a hidden tab.\n\n## Check\n\nThe totals match the sheet."
        );
    }

    #[test]
    fn a_body_alone_is_kept_and_nothing_at_all_is_refused() {
        assert_eq!(body_of(&json!({"body": " 1. Do it. "})).unwrap(), "1. Do it.");
        assert!(body_of(&json!({})).is_err());
        assert!(body_of(&json!({"body": "x", "pitfalls": ["y"]})).is_err());
        assert!(body_of(&json!({"steps": "one"})).is_err());
        let nine: Vec<String> = (1..=9).map(|n| format!("step {n}")).collect();
        assert!(body_of(&json!({"steps": nine})).unwrap_err().contains("at most 8"));
    }

    #[test]
    fn a_skill_that_repeats_another_is_found_by_its_name_or_its_use() {
        let have = [("weekly-sales-report", "Writes the weekly sales report on Fridays."), ("invoice-check", "Checks a supplier invoice against the order.")];
        assert_eq!(repeats("sales-report-weekly", "Something else entirely here", have), Some("weekly-sales-report"));
        assert_eq!(repeats("monthly-report", "Writes the monthly report.", have), None);
        assert_eq!(repeats("supplier-bills", "Checks supplier invoice against order", have), Some("invoice-check"));
        // Its own name is not a repeat: that is an update.
        assert_eq!(repeats("invoice-check", "Checks a supplier invoice against the order.", have), None);
    }
}
