//! One question to a model and its one answer, outside a turn: for the small jobs beside a chat that need a model's
//! judgement (going over what a bot noted, deciding a routine's condition, a bot's advisor). A bot on Claude asks
//! through the Claude CLI and one on Codex through Codex; a bot on codezal asks its provider directly with its owner's
//! key, so the text goes where the bot's own turns already go. Bots on other agents get no answer here, rather than
//! their chats going to a provider they never use. A bot over its spending limit gets no answer, and what an answer
//! costs is written to the bot's usage.

use crate::App;
use crate::hub::ChatRow;
use engine::complete::Completion;
use serde_json::{Value, json};
use std::time::Duration;

/// The longest answer `ask` asks for, in tokens: these jobs want a short verdict or a list of changes.
const MAX_TOKENS: u32 = 4000;

/// Which model answers.
#[derive(Clone, Copy, Debug)]
pub enum Model<'a> {
    /// A small, quick model of the bot's engine: Haiku for Claude, the light one of those Codex lists; on codezal the
    /// bot's own model, as no smaller one of its provider is known.
    Small,
    /// The bot's own model.
    Own,
    /// A model given by name: a Claude model, or `provider/model` for codezal.
    Named(&'a str),
}

/// Whether a model can be asked here for `chat`'s bot: a job that keeps count of its asks leaves the others out first.
pub(crate) fn can_ask(app: &App, chat: &ChatRow) -> bool {
    use crate::EngineChoice;
    matches!((&app.config.engine, chat.engine.as_str()), (EngineChoice::Script, _) | (_, "codezal" | "codex") | (EngineChoice::Claude(_), "claude"))
}

/// Asks once, for `chat`'s bot. `system` holds only fixed instructions (for Claude it goes on a command line);
/// what is private goes in `user`. `usage_id` names the job in the bot's usage (`memory-review-…`); when `chat` has a
/// running turn and `usage_id` is none, the cost goes on that turn. `script` is the answer under the script engine,
/// which tests run.
#[expect(clippy::too_many_arguments)]
pub async fn ask(
    app: &App,
    chat: &ChatRow,
    model: Model<'_>,
    system: &str,
    user: &str,
    wait: Duration,
    usage_id: Option<&str>,
    script: impl FnOnce() -> String,
) -> anyhow::Result<Completion> {
    ask_up_to(app, chat, model, system, user, wait, usage_id, MAX_TOKENS, script).await
}

/// As `ask`, with the longest answer a provider is asked for, in tokens; a reasoning model's thinking counts in it.
/// The Claude CLI and Codex take no such limit.
#[expect(clippy::too_many_arguments)]
pub async fn ask_up_to(
    app: &App,
    chat: &ChatRow,
    model: Model<'_>,
    system: &str,
    user: &str,
    wait: Duration,
    usage_id: Option<&str>,
    max_tokens: u32,
    script: impl FnOnce() -> String,
) -> anyhow::Result<Completion> {
    if let Some(why) = crate::usage::reached(app, chat).await? {
        anyhow::bail!("{}", why.render(i18n::Locale::En));
    }
    let answer = match (&app.config.engine, chat.engine.as_str()) {
        // Codex answers its bots whatever answers the others.
        (_, "codex") => codex(app, chat, model, system, user, wait).await?,
        (crate::EngineChoice::Script, _) => {
            let usage = engine::ModelUsage { model: "script-one-shot".into(), input_tokens: 10, output_tokens: 5, cost_usd: Some(0.0), ..Default::default() };
            Completion { text: script(), usage: engine::Usage { models: vec![usage] } }
        }
        (_, "codezal") => {
            let named = match model {
                Model::Named(m) => m.to_owned(),
                Model::Small | Model::Own => chat.bot.model.clone().unwrap_or_default(),
            };
            provider(app, chat, &named, system, user, wait, max_tokens).await?
        }
        (crate::EngineChoice::Claude(config), "claude") => {
            let named = match model {
                Model::Named(m) => m.to_owned(),
                Model::Own => chat.bot.model.clone().filter(|m| !m.is_empty() && !m.contains('/')).unwrap_or_else(|| "sonnet".into()),
                Model::Small => "haiku".into(),
            };
            let scratch = Scratch(app.config.data_dir.join("private").join(format!("ask-{}", uuid::Uuid::new_v4())));
            engine::complete::claude(config, &scratch.0, &named, system, user, wait).await?
        }
        // Other agents' chats are not sent to a provider their bot never uses; these jobs are left undone for them.
        (_, other) => anyhow::bail!("a {other} bot has no model this server asks on the side"),
    };
    match usage_id {
        Some(id) => crate::usage::record_in(app, chat, id, &answer.usage).await?,
        None => crate::usage::record(app, chat, &answer.usage).await?,
    }
    Ok(answer)
}

/// Asks through the Codex account the bot runs on now. Its light model answers the small jobs, with the least effort it takes: the
/// plan they are paid from is the one every Codex bot works on.
async fn codex(app: &App, chat: &ChatRow, model: Model<'_>, system: &str, user: &str, wait: Duration) -> anyhow::Result<Completion> {
    let account = crate::turn_trouble::start_account(&app.runners.resting, "codex", &chat.bot, None, crate::now_ms());
    let listed = crate::models::codex(app, &account, i18n::Locale::En).await.models;
    let own = chat.bot.model.clone().filter(|m| !m.is_empty() && !m.contains('/'));
    let named = match model {
        Model::Named(m) => Some(m.to_owned()),
        Model::Own => own,
        Model::Small => light(&listed).or(own),
    };
    // The one with an empty id stands for Codex's default.
    let efforts = listed.iter().find(|m| m.id == named.as_deref().unwrap_or_default()).and_then(|m| m.efforts.as_ref());
    let effort = (matches!(model, Model::Small) && efforts.is_some_and(|e| e.iter().any(|e| e == "low"))).then_some("low");
    let scratch = Scratch(app.config.data_dir.join("private").join(format!("ask-{}", uuid::Uuid::new_v4())));
    engine::codex::complete(&crate::account_logins::codex(app, &account), &scratch.0, named.as_deref(), effort, system, user, wait).await
}

/// The newest of the light models Codex lists. Codex says nothing that tells them apart but their names, which keep a
/// word for the tier.
fn light(listed: &[protocol::ModelChoice]) -> Option<String> {
    listed.iter().find(|m| m.id.split('-').any(|word| matches!(word, "luna" | "mini" | "nano"))).map(|m| m.id.clone())
}

/// Asks a codezal bot's provider with its owner's key: Anthropic's messages API, or chat completions, which every
/// other provider here speaks.
async fn provider(app: &App, chat: &ChatRow, model: &str, system: &str, user: &str, wait: Duration, max_tokens: u32) -> anyhow::Result<Completion> {
    let (provider_id, id) = engine::codezal::split_model(model).ok_or_else(|| anyhow::anyhow!("{}", engine::codezal::model_problem(model).unwrap_or_default()))?;
    let owner = chat.bot.owner.as_deref().unwrap_or(&chat.owner);
    let (sealed, base_url) = app.hub.provider_key(owner, provider_id).await?.ok_or_else(|| anyhow::anyhow!("the bot's owner has no key for {provider_id}"))?;
    let api_key = app.secrets.open(&sealed, &crate::secrets::provider_bound(owner, provider_id)).ok_or_else(|| anyhow::anyhow!("the key for {provider_id} cannot be read"))?;
    let given = engine::codezal::Provider { id: provider_id.into(), api_key, base_url };
    let (api, base, headers) = engine::codezal::endpoint(&given);
    let anthropic = api == "anthropic";
    let url = if !anthropic {
        format!("{base}/chat/completions")
    } else if base.ends_with("/v1") {
        format!("{base}/messages")
    } else {
        format!("{base}/v1/messages")
    };
    let body = body(api, &engine::codezal::sent_id(provider_id, id), system, user, max_tokens);
    let mut request = app.http.post(&url).timeout(wait).json(&body);
    for (k, v) in &headers {
        request = request.header(k, v);
    }
    if anthropic {
        request = request.header("anthropic-version", "2023-06-01");
    }
    let response = request.send().await.map_err(|e| anyhow::anyhow!("cannot reach {provider_id}: {}", e.without_url()))?;
    let status = response.status();
    let v: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let why = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("no reason given");
        anyhow::bail!("{provider_id} answered {status}: {why}");
    }
    parse(&v, anthropic, model).ok_or_else(|| anyhow::anyhow!("{provider_id} gave no answer"))
}

/// What a provider is sent, by the API it is spoken to with (`codezal::endpoint`).
fn body(api: &str, id: &str, system: &str, user: &str, max_tokens: u32) -> Value {
    if api == "anthropic" {
        return json!({"model": id, "max_tokens": max_tokens, "system": system, "messages": [{"role": "user", "content": user}]});
    }
    // OpenAI's reasoning models refuse `max_tokens`, which OpenAI and xAI have both given up for
    // `max_completion_tokens`; the other providers here, OpenAI-compatible, still read `max_tokens`.
    let limit = if api == "_openai-responses" { "max_completion_tokens" } else { "max_tokens" };
    let mut body = json!({"model": id, "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}]});
    if let Some(fields) = body.as_object_mut() {
        fields.insert(limit.to_owned(), json!(max_tokens));
    }
    body
}

/// The text and the tokens of a provider's answer.
fn parse(v: &Value, anthropic: bool, model: &str) -> Option<Completion> {
    let count = |p: &str| v.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    let (text, input, output) = if anthropic {
        let text: String = v.get("content")?.as_array()?.iter().filter_map(|c| c.get("text").and_then(Value::as_str)).collect();
        (text, count("/usage/input_tokens"), count("/usage/output_tokens"))
    } else {
        let text = v.pointer("/choices/0/message/content")?.as_str()?.to_owned();
        (text, count("/usage/prompt_tokens"), count("/usage/completion_tokens"))
    };
    let usage = engine::ModelUsage { model: model.to_owned(), input_tokens: input, output_tokens: output, ..Default::default() };
    Some(Completion { text, usage: engine::Usage { models: vec![usage] } })
}

/// The JSON object in a model's answer, which may wrap it in words, themselves with braces (`the {name} field`), or a
/// code fence. None when the answer holds two, as which one is meant is not known, or one that breaks off: a whole
/// object inside a broken one is a part of the answer, not the answer.
pub fn json_in(text: &str) -> Option<Value> {
    let mut found: Option<Value> = None;
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let (_, from) = rest.split_at(start);
        let inside = from.strip_prefix('{')?;
        // Only an object goes on with a key or closes at once; any other brace is the words' own.
        if !inside.trim_start().starts_with(['"', '}']) {
            rest = inside;
            continue;
        }
        let mut objects = serde_json::Deserializer::from_str(from).into_iter::<Value>();
        let object = objects.next()?.ok()?;
        rest = from.get(objects.byte_offset()..)?;
        // An empty pair of braces in the words is no second answer.
        let empty = |v: &Value| v.as_object().is_some_and(serde_json::Map::is_empty);
        match &found {
            Some(_) if empty(&object) => {}
            Some(earlier) if !empty(earlier) => return None,
            _ => found = Some(object),
        }
    }
    found
}

/// Keeps handed-over text from closing or opening a tag of its own inside the data.
pub fn data(s: &str) -> String {
    s.replace('<', "\\u003c")
}

/// An empty folder for one question, removed with it.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_answer_shapes_give_their_text_and_tokens() {
        let a = json!({"content": [{"type": "text", "text": "yes"}], "usage": {"input_tokens": 12, "output_tokens": 1}});
        let got = parse(&a, true, "anthropic/claude-haiku").unwrap();
        assert_eq!((got.text.as_str(), got.usage.models[0].input_tokens), ("yes", 12));
        let o = json!({"choices": [{"message": {"content": "no"}}], "usage": {"prompt_tokens": 7, "completion_tokens": 2}});
        let got = parse(&o, false, "openai/gpt-5-mini").unwrap();
        assert_eq!((got.text.as_str(), got.usage.models[0].output_tokens), ("no", 2));
        assert!(parse(&json!({"error": {}}), false, "x").is_none());
    }

    #[test]
    fn openai_and_xai_are_given_the_limit_as_max_completion_tokens() {
        let responses = body("_openai-responses", "gpt-5", "s", "u", 16_000);
        assert_eq!((responses["max_completion_tokens"].as_u64(), responses.get("max_tokens")), (Some(16_000), None));
        let compatible = body("openai", "deepseek-flash", "s", "u", 4000);
        assert_eq!((compatible["max_tokens"].as_u64(), compatible.get("max_completion_tokens")), (Some(4000), None));
        assert_eq!(compatible["messages"][0]["role"], "system");
        let anthropic = body("anthropic", "claude-opus", "s", "u", 4000);
        assert_eq!((anthropic["max_tokens"].as_u64(), anthropic["system"].as_str()), (Some(4000), Some("s")));
    }

    #[test]
    fn the_small_jobs_go_to_the_newest_light_model_codex_lists() {
        let listed = |ids: &[&str]| ids.iter().map(|id| protocol::ModelChoice { id: (*id).into(), ..Default::default() }).collect::<Vec<_>>();
        assert_eq!(light(&listed(&["", "gpt-6.2-sol", "gpt-6-luna", "gpt-5.6-luna"])).as_deref(), Some("gpt-6-luna"));
        assert_eq!(light(&listed(&["", "gpt-5.4", "gpt-5.4-mini"])).as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(light(&listed(&["", "gemini-3"])), None, "a word of the name, not a part of one");
    }

    #[test]
    fn json_is_found_inside_words_and_fences() {
        assert_eq!(json_in("Sure:\n```json\n{\"answer\": \"yes\"}\n```").unwrap()["answer"], "yes");
        assert!(json_in("no json").is_none());
        assert_eq!(json_in("{}").unwrap(), json!({}));
    }

    #[test]
    fn braces_in_the_words_around_the_json_do_not_hide_it() {
        for text in [
            "The {name} field is set. {\"answer\": \"yes\"}",
            "{\"answer\": \"yes\"}\nNote: {name} was left out }.",
            "fn main() {} was looked at.\n{ \"answer\": \"yes\" }",
            "{\"answer\": \"yes\"} for fn main() {}",
        ] {
            assert_eq!(json_in(text).unwrap()["answer"], "yes", "{text}");
        }
        assert_eq!(json_in("{x} {\"a\": {\"b\": \"}{\"}}").unwrap()["a"]["b"], "}{");
    }

    #[test]
    fn an_answer_that_breaks_off_or_holds_two_objects_is_none() {
        assert!(json_in("{\"operations\": [{\"op\": \"add\"}, {\"op\": ").is_none(), "no part is taken for the whole");
        assert!(json_in("{\"answer\": \"yes\"} or {\"answer\": \"no\"}").is_none());
    }
}
