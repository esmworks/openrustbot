//! The models Claude Code offers, as its answer to the `initialize` request lists them.

use serde_json::Value;

/// A model the CLI offers: the value `--model` takes, its name, and the efforts it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeModel {
    pub value: String,
    pub name: String,
    pub efforts: Vec<String>,
    /// For `default`: the model it stands for now, which the CLI gives first in its description
    /// ("Opus 5.5 · For complex work").
    pub stands_for: Option<String>,
}

/// The models in the `models` array of that answer.
pub(crate) fn parse(models: &Value) -> Vec<ClaudeModel> {
    models
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let value = m["value"].as_str()?.to_owned();
            let name = m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(&value).to_owned();
            // A model that does not say it takes an effort takes none.
            let levels = m["supportedEffortLevels"].as_array().into_iter().flatten().filter_map(|l| l.as_str());
            let efforts = if m["supportsEffort"] == true { levels.map(str::to_owned).collect() } else { vec![] };
            let stands_for = (value == "default")
                .then(|| m["description"].as_str())
                .flatten()
                .and_then(|d| d.split(" · ").next())
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned);
            Some(ClaudeModel { value, name, efforts, stands_for })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_default_tells_the_model_it_stands_for_and_the_others_do_not() {
        let models = parse(&json!([
            {"value": "default", "displayName": "Default (recommended)", "description": "Opus 5.5 · For complex work and everyday tasks"},
            {"value": "opus", "displayName": "Opus 5.5", "description": "For complex work and everyday tasks", "supportsEffort": true, "supportedEffortLevels": ["low", "high"]},
            {"value": "sonnet", "displayName": ""},
        ]));
        assert_eq!(models[0].stands_for.as_deref(), Some("Opus 5.5"));
        assert_eq!((models[1].stands_for.as_deref(), models[1].efforts.clone()), (None, vec!["low".to_owned(), "high".to_owned()]));
        assert_eq!((models[2].name.as_str(), models[2].efforts.is_empty()), ("sonnet", true), "no name: its value");
    }
}
