//! The models a bot can be given, for the model picker: Claude's, from the CLI's own answer, and each provider's,
//! from its `/models` list with the person's key. Each list is kept for a while: asking starts a CLI or makes a
//! request to the provider.

use crate::App;
use i18n::{Key, Locale, Text};
use protocol::plan::own_account;
use protocol::{ModelChoice, ModelList};
use std::time::{Duration, Instant};

/// How long a list is kept. A provider key set or removed drops its person's lists at once.
const KEEP: Duration = Duration::from_secs(30 * 60);

/// A list as it was read: when, its models, and its error untranslated.
type Entry = (Instant, Vec<ModelChoice>, Option<Text>);

/// Kept lists, by `claude` or `<person>/<provider>`; and the subscriptions whose finished sign-in has dropped its
/// list already, as the page asks about a finished one again and again until it is closed.
#[derive(Default)]
pub struct Kept(tokio::sync::Mutex<std::collections::HashMap<String, Entry>>, std::sync::Mutex<std::collections::HashSet<String>>);

impl Kept {
    async fn get(&self, key: &str) -> Option<(Vec<ModelChoice>, Option<Text>)> {
        let kept = self.0.lock().await;
        kept.get(key).filter(|(at, ..)| at.elapsed() < KEEP).map(|(_, m, e)| (m.clone(), e.clone()))
    }

    /// The last list read without an error, however old: what a failed reading shows rather than nothing, as the
    /// models it named are most likely still there.
    async fn last_good(&self, key: &str) -> Option<Vec<ModelChoice>> {
        let kept = self.0.lock().await;
        kept.get(key).filter(|(_, m, e)| e.is_none() && !m.is_empty()).map(|(_, m, _)| m.clone())
    }

    async fn put(&self, key: String, models: Vec<ModelChoice>, error: Option<Text>) {
        self.0.lock().await.insert(key, (Instant::now(), models, error));
    }

    /// A sign-in to `account` of `engine` (`account_logins`) started, or it was signed out: its list is forgotten, and
    /// forgotten again once a sign-in finishes. Another account may have another plan, and so other models, which the
    /// picker would otherwise not show for half an hour.
    pub async fn sign_in_changed(&self, engine: &str, account: &str) {
        let key = list_key(engine, account);
        self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&key);
        self.0.lock().await.remove(&key);
    }

    /// A sign-in to `account` was seen finished: its list goes the first time only.
    pub async fn sign_in_finished(&self, engine: &str, account: &str) {
        let key = list_key(engine, account);
        if self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.clone()) {
            self.0.lock().await.remove(&key);
        }
    }

    /// Forgets a person's provider lists, after their keys changed.
    pub async fn forget(&self, person: &str) {
        let prefix = format!("{person}/");
        self.0.lock().await.retain(|k, _| !k.starts_with(&prefix));
    }
}

/// What the list of `engine` on `account` is kept under: accounts of one service may have different models.
fn list_key(engine: &str, account: &str) -> String {
    let list = if matches!(engine, "claude" | "codex") { engine.to_owned() } else { format!("agent:{engine}") };
    if own_account(engine).is_none_or(|own| own == account) { list } else { format!("{list}@{account}") }
}

/// The account a list of models is asked for: the one a request names when it is of `engine`, else the server's own
/// sign-in, or the first added account signed in while that one is not; `None` when there is no such account.
pub async fn account_for(app: &App, engine: &str, named: Option<&str>) -> anyhow::Result<Option<String>> {
    match named.filter(|a| !a.is_empty() && *a != protocol::DEFAULT_ACCOUNT) {
        Some(id) => Ok(crate::ai_accounts::find(app, id).await?.filter(|a| a.kind == engine).map(|a| a.id)),
        None => Ok(Some(crate::account_logins::standing_in(app, engine).await?.unwrap_or_else(|| own_account(engine).unwrap_or(engine).to_owned()))),
    }
}

/// Claude's own short names, offered when the CLI cannot be asked.
const CLAUDE_FALLBACK: &[(&str, &str)] = &[("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

/// Whether Claude's CLI said, in the list last read, that `model` (empty for its default) takes `effort`; false while
/// no list is kept.
pub async fn claude_takes(app: &App, model: &str, effort: &str) -> bool {
    let Some((models, _)) = app.models.get("claude").await else { return false };
    models.iter().find(|m| m.id == model).and_then(|m| m.efforts.as_ref()).is_some_and(|e| e.iter().any(|e| e == effort))
}

/// Claude's models. A server that runs no Claude lists none.
pub async fn claude(app: &App, locale: Locale) -> ModelList {
    let crate::EngineChoice::Claude(config) = &app.config.engine else { return ModelList::default() };
    let (models, error) = match app.models.get("claude").await {
        Some(kept) => kept,
        None => {
            let scratch = app.config.data_dir.join("private").join(format!("models-{}", uuid::Uuid::new_v4()));
            let read = engine::claude::Claude::models(config.clone(), &scratch).await;
            let _ = tokio::fs::remove_dir_all(&scratch).await;
            match read {
                Ok(list) if !list.is_empty() => {
                    // `default` is the bot without a model of its own, whose model is empty; it is listed for the
                    // efforts that default takes.
                    let models: Vec<ModelChoice> = list
                        .into_iter()
                        .map(|m| ModelChoice { id: if m.value == "default" { String::new() } else { m.value }, name: m.name, efforts: Some(m.efforts), stands_for: m.stands_for })
                        .collect();
                    app.models.put("claude".into(), models.clone(), None).await;
                    (models, None)
                }
                // Not kept: the next opening asks again, as a sign-in may have been fixed meanwhile.
                other => {
                    if let Err(e) = other {
                        tracing::warn!("cannot read Claude's models: {e:#}");
                    }
                    let models = match app.models.last_good("claude").await {
                        Some(models) => models,
                        None => CLAUDE_FALLBACK.iter().map(|(id, name)| ModelChoice { id: (*id).into(), name: (*name).into(), efforts: None, ..Default::default() }).collect(),
                    };
                    (models, Some(Key::ClaudeModelsFailed.into()))
                }
            }
        }
    };
    ModelList { models, error: error.map(|e| e.render(locale)) }
}

/// Codex's models on `account`, from its own `model/list`. Not listed (and said why) when Codex
/// cannot be asked, as a sign-in may be fixed meanwhile.
pub async fn codex(app: &App, account: &str, locale: Locale) -> ModelList {
    let key = list_key("codex", account);
    let (models, error) = match app.models.get(&key).await {
        Some(kept) => kept,
        None => {
            let scratch = app.config.data_dir.join("private").join(format!("models-{}", uuid::Uuid::new_v4()));
            let read = engine::codex::models(&crate::account_logins::codex(app, account), &scratch).await;
            let _ = tokio::fs::remove_dir_all(&scratch).await;
            match read {
                Ok(list) if !list.is_empty() => {
                    let efforts = |m: &engine::codex::Model| m.efforts.iter().filter(|e| protocol::EFFORTS.contains(&e.as_str())).cloned().collect::<Vec<_>>();
                    // The bot without a model of its own is listed with an empty id, for the efforts its default takes.
                    let default = list.iter().find(|m| m.is_default).or(list.first()).map(&efforts);
                    let mut models = vec![ModelChoice { id: String::new(), name: "Default".into(), efforts: default, ..Default::default() }];
                    models.extend(list.iter().map(|m| ModelChoice { id: m.id.clone(), name: m.name.clone(), efforts: Some(efforts(m)), ..Default::default() }));
                    app.models.put(key, models.clone(), None).await;
                    (models, None)
                }
                other => {
                    let why = match other {
                        Ok(_) => "it listed none".to_owned(),
                        Err(e) => {
                            tracing::warn!("cannot read Codex's models: {e:#}");
                            format!("{e:#}")
                        }
                    };
                    (app.models.last_good(&key).await.unwrap_or_default(), Some(Text::with(Key::CodexModelsFailed, [("why", why)])))
                }
            }
        }
    };
    ModelList { models, error: error.map(|e| e.render(locale)) }
}

/// The models of one of the other coding agents, from the model option of a session opened with it. The bot
/// without a model of its own is listed with an empty id and runs on the agent's default. An agent that is not
/// installed, is not signed in or lists none is listed with no models and says why.
pub async fn agent(app: &App, spec: &'static engine::agents::AgentSpec, account: &str, locale: Locale) -> ModelList {
    let key = list_key(spec.id, account);
    let (models, error) = match app.models.get(&key).await {
        Some(kept) => kept,
        None if !app.config.agents.installed(spec) => (vec![], Some(Text::with(Key::AgentNotInstalled, [("agent", spec.name.to_owned())]))),
        None => {
            let scratch = app.config.data_dir.join("private").join(format!("models-{}", uuid::Uuid::new_v4()));
            let read = engine::agents::models(&crate::account_logins::agents(app, spec.id, account), spec, &scratch).await;
            let _ = tokio::fs::remove_dir_all(&scratch).await;
            match read {
                Ok(list) if !list.models.is_empty() => {
                    let mut models = vec![ModelChoice { id: String::new(), name: "Default".into(), efforts: None, ..Default::default() }];
                    models.extend(list.models.into_iter().map(|(id, name)| ModelChoice { id, name, efforts: None, ..Default::default() }));
                    app.models.put(key, models.clone(), None).await;
                    (models, None)
                }
                other => {
                    let why = match other {
                        Ok(_) => "it listed none".to_owned(),
                        Err(e) => {
                            tracing::warn!("cannot read {}'s models: {e:#}", spec.name);
                            format!("{e:#}")
                        }
                    };
                    (app.models.last_good(&key).await.unwrap_or_default(), Some(Text::with(Key::AgentModelsFailed, [("agent", spec.name.to_owned()), ("why", why)])))
                }
            }
        }
    };
    ModelList { models, error: error.map(|e| e.render(locale)) }
}

/// A provider's models, with the person's key for it.
pub async fn provider(app: &App, person: &str, provider: &str, name: &str, locale: Locale) -> ModelList {
    let key = format!("{person}/{provider}");
    let (models, error) = match app.models.get(&key).await {
        Some(kept) => kept,
        None => {
            let (models, error) = read(app, person, provider, name).await;
            // A provider that could not be reached, or did not answer with its list, is asked again next time, and
            // until then its last list shows with the error. A refused or missing key shows none: none can be used.
            let passing = matches!(&error, Some(Text::Key(Key::ModelsUnreachable | Key::ModelsNotListed, _)));
            if passing {
                (app.models.last_good(&key).await.unwrap_or(models), error)
            } else {
                app.models.put(key, models.clone(), error.clone()).await;
                (models, error)
            }
        }
    };
    ModelList { models, error: error.map(|e| e.render(locale)) }
}

/// How long an own endpoint may take to say whether an address of it lists models, while its settings are saved.
const PROBE: Duration = Duration::from_secs(5);

/// The address to keep for an own endpoint given as `base`. Most answer under `/v1`, which is easily left out: one
/// given with no path that lists no models there, but does under `/v1`, is kept with it. An endpoint that lists none
/// at either, or cannot be reached now, is kept as it was given.
pub(crate) async fn listing_address(app: &App, base: &str, api_key: &str) -> String {
    let given = base.trim_end_matches('/');
    if !reqwest::Url::parse(given).is_ok_and(|u| u.path() == "/" && u.query().is_none() && u.fragment().is_none()) {
        return base.to_owned();
    }
    let probe = engine::codezal::Provider { id: "custom".into(), api_key: api_key.into(), base_url: Some(given.into()) };
    let (_, _, headers) = engine::codezal::endpoint(&probe);
    let lists = async |address: &str| -> reqwest::Result<bool> {
        let mut request = app.http.get(format!("{address}/models")).timeout(PROBE).header("accept", "application/json");
        for (k, v) in &headers {
            request = request.header(k, v);
        }
        let answer = request.send().await?;
        Ok(answer.status().is_success() && answer.json::<serde_json::Value>().await.ok().and_then(|b| parse(&b, false)).is_some())
    };
    let under = format!("{given}/v1");
    match lists(given).await {
        Ok(false) if lists(&under).await.unwrap_or(false) => under,
        _ => base.to_owned(),
    }
}

async fn read(app: &App, person: &str, provider: &str, name: &str) -> (Vec<ModelChoice>, Option<Text>) {
    let named = |key: Key| Some(Text::with(key, [("provider", name.to_owned())]));
    let given = match app.hub.provider_key(person, provider).await {
        Ok(Some((sealed, base_url))) => app
            .secrets
            .open(&sealed, &crate::secrets::provider_bound(person, provider))
            .map(|api_key| engine::codezal::Provider { id: provider.into(), api_key, base_url }),
        Ok(None) => None,
        Err(e) => {
            tracing::error!("cannot read the provider key: {e:#}");
            None
        }
    };
    let Some(given) = given else { return (vec![], named(Key::ModelsNeedKey)) };
    let (api, base, headers) = engine::codezal::endpoint(&given);
    let url = match api {
        "anthropic" if base.ends_with("/v1") => format!("{base}/models?limit=1000"),
        "anthropic" => format!("{base}/v1/models?limit=1000"),
        // OpenRouter lists every model without a key; this list is the key's own.
        _ if base.contains("openrouter.ai") => format!("{base}/models/user"),
        _ => format!("{base}/models"),
    };
    let mut request = app.http.get(&url).timeout(Duration::from_secs(20)).header("accept", "application/json");
    for (k, v) in &headers {
        request = request.header(k, v);
    }
    if api == "anthropic" {
        request = request.header("anthropic-version", "2023-06-01");
    }
    let response = match request.send().await {
        Ok(r) => r,
        Err(e) => {
            tracing::info!(provider, "cannot reach the provider for its models: {e}");
            return (vec![], named(Key::ModelsUnreachable));
        }
    };
    match response.status().as_u16() {
        401 | 403 => return (vec![], named(Key::ModelsKeyRefused)),
        s if !(200..300).contains(&s) => return (vec![], named(Key::ModelsNotListed)),
        _ => {}
    }
    match response.json::<serde_json::Value>().await.ok().and_then(|b| parse(&b, api == "anthropic")) {
        Some(models) => (models, None),
        None => (vec![], named(Key::ModelsNotListed)),
    }
}

/// Whether a bot can run on a listed model, where the provider says so, as Venice does: one that takes no tools
/// could do nothing here, and one with end-to-end encryption is for a client that encrypts each message itself.
fn answers_bots(m: &serde_json::Value) -> bool {
    let says = |what: &str| m.pointer(&format!("/model_spec/capabilities/{what}")).and_then(serde_json::Value::as_bool);
    says("supportsFunctionCalling") != Some(false) && says("supportsE2EE") != Some(true)
}

/// The models of a `{"data": [{"id": …}]}` answer, or of a bare list of them. Anthropic lists the newest first,
/// which is kept; the others are put in order by id.
fn parse(body: &serde_json::Value, newest_first: bool) -> Option<Vec<ModelChoice>> {
    let items = body.get("data").unwrap_or(body).as_array()?;
    let mut out: Vec<ModelChoice> = items
        .iter()
        .filter(|m| answers_bots(m))
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?.to_owned();
            let name = m.get("display_name").or_else(|| m.get("name")).or_else(|| m.pointer("/model_spec/name")).and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or(&id).to_owned();
            // Providers do not say which efforts a model takes.
            Some(ModelChoice { id, name, efforts: None, ..Default::default() })
        })
        .collect();
    if !newest_first {
        out.sort_by(|a, b| a.id.cmp(&b.id));
    }
    out.dedup_by(|a, b| a.id == b.id);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn a_finished_sign_in_drops_its_list_once_and_a_new_one_again() {
        let kept = Kept::default();
        let one = vec![ModelChoice { id: "m".into(), name: "M".into(), efforts: None, ..Default::default() }];
        kept.put("codex".into(), one.clone(), None).await;
        kept.put("agent:antigravity".into(), one.clone(), None).await;
        kept.sign_in_finished("codex", "codex").await;
        assert!(kept.get("codex").await.is_none());
        assert!(kept.get("agent:antigravity").await.is_some(), "another subscription's list stays");
        // The page asks again while the finished sign-in is shown: the list read since stays.
        kept.put("codex".into(), one.clone(), None).await;
        kept.sign_in_finished("codex", "codex").await;
        assert!(kept.get("codex").await.is_some());
        kept.sign_in_changed("codex", "codex").await;
        assert!(kept.get("codex").await.is_none());
        kept.put("codex".into(), one, None).await;
        kept.sign_in_finished("codex", "codex").await;
        assert!(kept.get("codex").await.is_none(), "the next sign-in's end drops it again");
        kept.sign_in_changed("antigravity", "antigravity").await;
        assert!(kept.get("agent:antigravity").await.is_none());
    }

    #[tokio::test]
    async fn the_last_good_list_outlives_its_keeping_and_an_error_does_not_count() {
        let kept = Kept::default();
        let one = vec![ModelChoice { id: "m".into(), name: "M".into(), efforts: None, ..Default::default() }];
        let old = Instant::now().checked_sub(KEEP + Duration::from_secs(1)).unwrap_or_else(Instant::now);
        kept.0.lock().await.insert("a".into(), (old, one.clone(), None));
        if old.elapsed() >= KEEP {
            assert!(kept.get("a").await.is_none(), "too old to be used as fresh");
        }
        assert_eq!(kept.last_good("a").await, Some(one));
        kept.put("b".into(), vec![], Some(Key::ModelsNotListed.into())).await;
        assert_eq!(kept.last_good("b").await, None);
        assert_eq!(kept.last_good("c").await, None);
    }

    #[test]
    fn a_list_reads_its_ids_and_names() {
        let body = json!({ "data": [{ "id": "b/m", "name": "B: M" }, { "id": "a/m" }, { "id": "a/m" }] });
        let got = parse(&body, false).unwrap();
        assert_eq!(got.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect::<Vec<_>>(), [("a/m", "a/m"), ("b/m", "B: M")]);
        let body = json!([{ "id": "claude-z", "display_name": "Z" }, { "id": "claude-a" }]);
        assert_eq!(parse(&body, true).unwrap()[0].name, "Z");
        assert!(parse(&json!({ "error": "x" }), false).is_none());
    }

    #[test]
    fn venice_s_list_gives_its_names_and_leaves_out_what_no_bot_can_run_on() {
        let model = |id: &str, name: &str, tools: bool, e2ee: bool| {
            json!({ "id": id, "model_spec": { "name": name, "capabilities": { "supportsFunctionCalling": tools, "supportsE2EE": e2ee } } })
        };
        let body = json!({ "data": [model("glm", "GLM 5.3", true, false), model("chat-only", "C", false, false), model("e2ee-glm", "E", true, true)] });
        let got = parse(&body, false).unwrap();
        assert_eq!(got.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect::<Vec<_>>(), [("glm", "GLM 5.3")]);
    }
}
