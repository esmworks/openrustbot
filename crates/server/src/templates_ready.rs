//! The ready-made teams (`templates.json`), in Turkish and English. A bot of one may start from a ready-made bot of
//! the catalog (`starter`), whose words, skills and face it takes, with what is its own in the team `add`ed to them.

use i18n::Locale;
use protocol::TeamTemplate;
use serde_json::{Map, Value, json};

/// The team `id` in `locale`.
pub fn one(id: &str, locale: Locale) -> Option<TeamTemplate> {
    all(locale).into_iter().find(|(have, _)| have == id).map(|(_, t)| t)
}

pub fn all(locale: Locale) -> Vec<(String, TeamTemplate)> {
    let list: Vec<Value> = serde_json::from_str(include_str!("../templates.json")).unwrap_or_default();
    list.into_iter()
        .filter_map(|team| {
            let mut team = spoken(team, locale);
            let whole = team.as_object_mut()?;
            let id = whole.remove("id")?.as_str()?.to_owned();
            whole.insert("version".into(), json!(protocol::TEMPLATE_VERSION));
            for agent in team.get_mut("agents")?.as_array_mut()? {
                started(agent.as_object_mut()?, locale)?;
            }
            serde_json::from_value(team).map(|t| (id, t)).ok()
        })
        .collect()
}

/// `v` with each text given as `{"tr": …, "en": …}` in the one language (English for any it has no words in).
fn spoken(v: Value, locale: Locale) -> Value {
    match v {
        Value::Object(mut o) if o.len() == 2 && o.contains_key("tr") && o.contains_key("en") => o.remove(if locale == Locale::Tr { "tr" } else { "en" }).unwrap_or_default(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, spoken(v, locale))).collect(),
        Value::Array(list) => list.into_iter().map(|v| spoken(v, locale)).collect(),
        other => other,
    }
}

fn started(agent: &mut Map<String, Value>, locale: Locale) -> Option<()> {
    let text = |v: Option<Value>| v.and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let starter = crate::catalog::starter(&text(agent.remove("starter")), locale)?;
    let add = text(agent.remove("add"));
    let instructions = if add.is_empty() { starter.instructions } else { format!("{}\n\n{add}", starter.instructions) };
    let mut skills = starter.skills;
    let more = agent.remove("moreSkills").and_then(|v| serde_json::from_value::<Vec<String>>(v).ok()).unwrap_or_default();
    skills.extend(more);
    agent.entry("name").or_insert(json!(starter.name));
    agent.entry("description").or_insert(json!(starter.description));
    agent.insert("instructions".into(), json!(instructions));
    agent.insert("skills".into(), json!(skills));
    agent.insert("avatar".into(), json!(starter.avatar));
    agent.insert("color".into(), json!(starter.color));
    agent.insert("browser".into(), json!(starter.browser));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn every_ready_made_team_can_be_made_in_both_languages() {
        let written: Vec<Value> = serde_json::from_str(include_str!("../templates.json")).unwrap();
        for locale in [Locale::Tr, Locale::En] {
            let teams = all(locale);
            assert_eq!(teams.len(), written.len());
            for (id, team) in teams {
                let whole = serde_json::to_value(&team).unwrap();
                assert!(!whole.to_string().contains("\"tr\":"), "{id} has a text in one language only");
                let read = crate::template_check::read(whole, locale).unwrap_or_else(|f| panic!("{id}: {}", f.2.render(locale)));
                let answers: HashMap<String, String> = read.params.iter().map(|p| (p.key.clone(), "Mavi".into())).collect();
                let filled = crate::template_check::fill(&read, &answers, locale).unwrap_or_else(|f| panic!("{id}: {}", f.2.render(locale)));
                let left = serde_json::to_string(&filled).unwrap();
                assert!(!left.contains("<<"), "{id} asks for something it does not name");
            }
        }
    }
}
