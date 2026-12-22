//! What models cost, for turns whose engine did not say what they cost.
//!
//! The list comes with the server (`prices.json`, made from models.dev's list), so a cost is known without the
//! network. The server fetches models.dev's list again once a day into `<data>/prices.json`, which is read in place
//! of the embedded one when it is there. Prices are US dollars per million tokens.
//!
//! Adapted from codezal's price list (MIT, Copyright (c) 2026 Esmworks), whose file format it keeps, so either
//! program's `prices.json` works in the other.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where the list is fetched from.
pub const SOURCE: &str = "https://models.dev/api.json";
const EMBEDDED: &str = include_str!("prices.json");
pub const FILE: &str = "prices.json";
/// How often the list is fetched again, and how long to wait after a fetch fails.
const REFRESH_EVERY: Duration = Duration::from_secs(24 * 3600);
const RETRY_AFTER: Duration = Duration::from_secs(3600);

/// The providers whose prices are kept, with the address their API answers on: models.dev names a provider by
/// it before its id, as one company's subscription and metered plans can share a name and differ in price.
const PROVIDERS: &[(&str, &str)] = &[
    ("anthropic", "https://api.anthropic.com"),
    ("openai", "https://api.openai.com/v1"),
    ("openrouter", "https://openrouter.ai/api/v1"),
    ("opencode-go", "https://opencode.ai/inference/go/openai/v1"),
    ("deepseek", "https://api.deepseek.com"),
    ("xai", "https://api.x.ai/v1"),
    ("moonshotai", "https://api.moonshot.ai/v1"),
    ("zai", "https://api.z.ai/api/coding/paas/v4"),
    ("groq", "https://api.groq.com/openai/v1"),
    ("venice", "https://api.venice.ai/api/v1"),
];

/// What a model's tokens cost, per million.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    /// The input price when missing.
    #[serde(default, alias = "cacheRead", skip_serializing_if = "Option::is_none")]
    pub cache_read: Option<f64>,
    #[serde(default, alias = "cacheWrite", skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<f64>,
}

/// A model's price: its rates, and other rates for requests above a size.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Price {
    #[serde(flatten)]
    pub rates: Rates,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiers: Vec<Tier>,
}

/// Rates for requests of more than `above` input tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    pub above: u64,
    #[serde(flatten)]
    pub rates: Rates,
}

impl Price {
    /// What one model's share of a turn cost, in dollars. `input` is only what the cache did not hold. A turn of
    /// several calls is priced as one, so a size tier applies when the turn's input passed it: a guess either way.
    pub fn cost(&self, m: &engine::ModelUsage) -> f64 {
        let all_input = m.input_tokens + m.cache_read_tokens + m.cache_write_tokens;
        let rates = self.tiers.iter().filter(|t| all_input > t.above).max_by_key(|t| t.above).map_or(&self.rates, |t| &t.rates);
        let per = |n: u64, rate: f64| n as f64 * rate / 1e6;
        per(m.input_tokens, rates.input)
            + per(m.cache_read_tokens, rates.cache_read.unwrap_or(rates.input))
            + per(m.cache_write_tokens, rates.cache_write.unwrap_or(rates.input))
            + per(m.output_tokens, rates.output)
    }
}

/// A list of prices: by provider, then by model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PriceFile {
    #[serde(default)]
    pub source: String,
    /// The day it was fetched.
    #[serde(default)]
    pub fetched: String,
    #[serde(default)]
    pub providers: BTreeMap<String, BTreeMap<String, Price>>,
}

impl PriceFile {
    /// The kept providers' prices in models.dev's list: a map of providers, each with its `api` address and a map
    /// of `models` that may have a `cost`.
    pub fn from_models_dev(api: &Value, source: &str, fetched: &str) -> PriceFile {
        let same = |a: &str, b: &str| a.trim_end_matches('/') == b.trim_end_matches('/');
        let mut providers = BTreeMap::new();
        for &(id, base_url) in PROVIDERS {
            let entry = api
                .as_object()
                .into_iter()
                .flatten()
                .map(|(_, p)| p)
                .find(|p| p.get("api").and_then(Value::as_str).is_some_and(|a| same(a, base_url)))
                .or_else(|| api.get(id));
            let Some(models) = entry.and_then(|p| p.get("models")).and_then(Value::as_object) else { continue };
            let prices: BTreeMap<String, Price> =
                models.iter().filter_map(|(model, m)| Some((model.clone(), models_dev_price(m.get("cost")?)?))).collect();
            if !prices.is_empty() {
                providers.insert(id.to_owned(), prices);
            }
        }
        PriceFile { source: source.into(), fetched: fetched.into(), providers }
    }

    fn count(&self) -> usize {
        self.providers.values().map(BTreeMap::len).sum()
    }
}

/// One model's `cost` in models.dev's list. Tiers by the size of the request are kept; others are not, as
/// nothing here says which would apply.
fn models_dev_price(cost: &Value) -> Option<Price> {
    let rates = |v: &Value| -> Option<Rates> {
        Some(Rates {
            input: v.get("input")?.as_f64()?,
            output: v.get("output")?.as_f64()?,
            cache_read: v.get("cache_read").and_then(Value::as_f64),
            cache_write: v.get("cache_write").and_then(Value::as_f64),
        })
    };
    let mut tiers: Vec<Tier> = cost
        .get("tiers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| t.pointer("/tier/type").and_then(Value::as_str) == Some("context"))
        .filter_map(|t| Some(Tier { above: t.pointer("/tier/size")?.as_u64()?, rates: rates(t)? }))
        .collect();
    // The older way of writing the one tier most models have.
    if tiers.is_empty()
        && let Some(r) = cost.get("context_over_200k").and_then(rates)
    {
        tiers.push(Tier { above: 200_000, rates: r });
    }
    tiers.sort_by_key(|t| t.above);
    Some(Price { rates: rates(cost)?, tiers })
}

/// The prices in use: the fetched list when there is one, then the embedded one.
#[derive(Clone)]
pub struct Prices {
    lists: Arc<RwLock<Vec<PriceFile>>>,
}

impl Prices {
    /// `<data>/prices.json` when it can be read, and the embedded list.
    pub fn load(data_dir: &Path) -> Prices {
        let mut lists = vec![];
        let path = data_dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<PriceFile>(&text) {
                Ok(f) => lists.push(f),
                Err(e) => tracing::warn!("{}: {e}; using the prices the server came with", path.display()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("{}: {e}", path.display()),
        }
        lists.push(embedded());
        Prices { lists: Arc::new(RwLock::new(lists)) }
    }

    /// The embedded list only.
    pub fn embedded() -> Prices {
        Prices { lists: Arc::new(RwLock::new(vec![embedded()])) }
    }

    /// What `m` cost when the model's price is known. `engine` says how the model is named: a Claude bot's model
    /// is Anthropic's id, a codex bot's is OpenAI's, a codezal bot's is `provider/model`. A model named without a provider takes the price
    /// the kept providers list it at, in their order.
    pub fn cost(&self, engine: &str, m: &engine::ModelUsage) -> Option<f64> {
        let lists = self.lists.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (provider, model) = match engine {
            "claude" => (Some("anthropic"), m.model.as_str()),
            // Codex runs OpenAI's models, named without a provider.
            "codex" => (Some("openai"), m.model.as_str()),
            _ => match m.model.split_once('/') {
                Some((p, rest)) => (Some(p), rest),
                None => (None, m.model.as_str()),
            },
        };
        // A model name may carry a variant the price list does not, like Claude's `[1m]` context window.
        let bare = model.split('[').next().unwrap_or(model);
        let find = |model: &str| -> Option<Price> {
            if let Some(p) = provider
                && let Some(price) = lists.iter().find_map(|l| l.providers.get(p)?.get(model))
            {
                return Some(price.clone());
            }
            lists.iter().find_map(|l| PROVIDERS.iter().find_map(|(p, _)| l.providers.get(*p)?.get(model))).cloned()
        };
        find(model).or_else(|| find(bare)).map(|p| p.cost(m))
    }

    fn replace(&self, fetched: PriceFile) {
        let mut lists = self.lists.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        *lists = vec![fetched, embedded()];
    }
}

#[expect(clippy::expect_used, reason = "the list is compiled into the binary")]
fn embedded() -> PriceFile {
    serde_json::from_str(EMBEDDED).expect("the embedded price list is valid")
}

/// Fetches models.dev's list, keeps the providers above, and writes it to `out`.
pub async fn fetch(http: &reqwest::Client, from: &str, out: &Path) -> anyhow::Result<PriceFile> {
    let resp = http.get(from).timeout(Duration::from_secs(60)).send().await.with_context(|| format!("fetching {from}"))?;
    if !resp.status().is_success() {
        bail!("fetching {from}: {}", resp.status());
    }
    let api: Value = resp.json().await.with_context(|| format!("reading {from}"))?;
    let fetched = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
    let file = PriceFile::from_models_dev(&api, from, &fetched);
    if file.count() == 0 {
        bail!("{from} has no prices for the providers the server knows");
    }
    write_atomic(out, &format!("{:#}\n", serde_json::to_value(&file)?))?;
    Ok(file)
}

fn write_atomic(out: &Path, text: &str) -> anyhow::Result<()> {
    let tmp: PathBuf = out.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, out).with_context(|| format!("writing {}", out.display()))?;
    Ok(())
}

/// Keeps the list fresh: fetches it when the kept one is older than a day, then once a day. `OPENRUSTBOT_PRICES_URL`
/// names another list (a mirror); set to `off`, nothing is fetched and the embedded list is used.
pub fn spawn_refresh(app: Arc<crate::App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // A new version may come with prices for models that had none.
        if let Err(e) = crate::usage::reprice(&app).await {
            tracing::warn!("cannot price earlier use: {e:#}");
        }
        let from = std::env::var("OPENRUSTBOT_PRICES_URL").unwrap_or_else(|_| SOURCE.to_owned());
        if from.trim() == "off" || from.trim().is_empty() {
            return;
        }
        let out = app.config.data_dir.join(FILE);
        let mut stopping = app.stopping.subscribe();
        loop {
            let age = std::fs::metadata(&out).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
            let wait = match age {
                Some(age) if age < REFRESH_EVERY => REFRESH_EVERY - age,
                _ => match fetch(&app.http, &from, &out).await {
                    Ok(file) => {
                        tracing::info!(models = file.count(), "model prices fetched");
                        app.prices.replace(file);
                        if let Err(e) = crate::usage::reprice(&app).await {
                            tracing::warn!("cannot price earlier use: {e:#}");
                        }
                        REFRESH_EVERY
                    }
                    Err(e) => {
                        tracing::warn!("cannot fetch model prices: {e:#}");
                        RETRY_AFTER
                    }
                },
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = stopping.wait_for(|s| *s) => return,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::ModelUsage;

    fn usage(model: &str, input: u64, output: u64, read: u64, write: u64) -> ModelUsage {
        ModelUsage {
            model: model.into(),
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: read,
            cache_write_tokens: write,
            cost_usd: None,
        }
    }

    #[test]
    fn a_turn_is_priced_by_its_engines_name_for_the_model() {
        let p = Prices::embedded();
        // Haiku 4.5 is $1 in, $5 out, $0.10 cache read, $1.25 cache write per million.
        let haiku = usage("claude-haiku-4-5", 1_000_000, 1_000_000, 1_000_000, 1_000_000);
        assert!((p.cost("claude", &haiku).unwrap() - 7.35).abs() < 1e-9);
        assert!((p.cost("claude", &usage("claude-haiku-4-5[1m]", 1_000_000, 0, 0, 0)).unwrap() - 1.0).abs() < 1e-9);
        assert!(p.cost("codezal", &usage("anthropic/claude-haiku-4-5", 1_000_000, 0, 0, 0)).is_some());
        assert_eq!(p.cost("codezal", &usage("custom/my-own-model", 10, 10, 0, 0)), None);
        assert_eq!(p.cost("script", &usage("script", 10, 10, 0, 0)), None);
    }

    #[test]
    fn models_dev_providers_are_found_by_address_then_id() {
        let api = serde_json::json!({
            "anthropic": { "api": "https://api.anthropic.com", "models": { "m": { "cost": { "input": 3.0, "output": 15.0 } } } },
            "some-plan": { "api": "https://opencode.ai/inference/go/openai/v1/", "models": {
                "g": { "cost": { "input": 0.0, "output": 0.0, "context_over_200k": { "input": 1.0, "output": 2.0 } } },
                "free": {} } },
        });
        let f = PriceFile::from_models_dev(&api, SOURCE, "2026-12-05");
        assert_eq!(f.providers["anthropic"]["m"].rates.output, 15.0);
        assert_eq!(f.providers["opencode-go"]["g"].tiers[0].above, 200_000);
        assert!(!f.providers["opencode-go"].contains_key("free"));
        assert_eq!(f.count(), 2);
    }

    #[test]
    fn the_embedded_list_reads() {
        assert!(embedded().count() > 100);
    }
}
