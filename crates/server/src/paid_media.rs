//! What the tools that make pictures and videos share. Each one is paid for with a provider key the bot's owner saved,
//! so a turn makes only a few (a looping bot must not run up a bill), and what a provider says back is kept clear of
//! the key.

use crate::App;
use crate::hub::ChatRow;
use crate::mcp::Caller;
use crate::media_settings::{self, Media};
use anyhow::{Context, bail};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// A provider's address and the headers that carry the owner's key.
pub struct Key {
    pub provider: &'static str,
    pub base: String,
    pub headers: Vec<(String, String)>,
    secret: String,
}

impl Key {
    /// `text` with the key put out of sight: a provider may echo the request back, and the key must not reach the bot.
    pub fn hide(&self, text: &str) -> String {
        if self.secret.is_empty() { text.to_owned() } else { text.replace(&self.secret, "***") }
    }

    pub fn request(&self, http: &reqwest::Client, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        let mut r = http.request(method, url);
        for (k, v) in &self.headers {
            r = r.header(k, v);
        }
        r
    }
}

/// The most redirects a made picture's or video's address is followed through.
const HOPS: usize = 5;

/// What a provider's temporary address holds (`what` is "picture" or "video"), at most `max` bytes, fetched without
/// the key. The address comes in the provider's answer, so it is followed by hand and every hop is checked: only the
/// provider's own origin (scheme, host and port) may be a private address (a provider run on the server's own network), and neither the answer
/// nor a redirect sends the server to another address there.
pub async fn download(app: &App, key: &Key, url: &str, timeout: std::time::Duration, max: usize, what: &str) -> anyhow::Result<Vec<u8>> {
    let failed = |why: String| anyhow::anyhow!("the {what} could not be fetched: {why}");
    let own = reqwest::Url::parse(&key.base).ok().map(|u| u.origin()).filter(url::Origin::is_tuple);
    let mut url = reqwest::Url::parse(url.trim()).map_err(|_| failed("the address cannot be read".into()))?;
    let deadline = std::time::Instant::now() + timeout;
    for _ in 0..=HOPS {
        let private = own.as_ref() == Some(&url.origin());
        crate::outbound::Outbound::check(&url, private).map_err(|why| failed(why.into()))?;
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let mut r = app.connections.outbound.client(private).get(url.clone()).timeout(left).send().await.map_err(|e| failed(crate::outbound::why(e)))?;
        if r.status().is_redirection() {
            let to = r.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).ok_or_else(|| failed("it was sent on without an address".into()))?;
            url = url.join(to).map_err(|_| failed("it was sent on to an address that cannot be read".into()))?;
            continue;
        }
        if !r.status().is_success() {
            return Err(failed(format!("HTTP {}", r.status())));
        }
        if r.content_length().is_some_and(|n| n > max as u64) {
            bail!("The {what} is too large.");
        }
        let mut data = Vec::new();
        while let Some(chunk) = r.chunk().await.map_err(|e| failed(crate::outbound::why(e)))? {
            if data.len() + chunk.len() > max {
                bail!("The {what} is too large.");
            }
            data.extend_from_slice(&chunk);
        }
        return Ok(data);
    }
    Err(failed("it was sent on too many times".into()))
}

/// Whose keys pay: the bot's owner, as for the bot's own model.
fn payer(chat: &ChatRow) -> &str {
    chat.bot.owner.as_deref().unwrap_or(&chat.owner)
}

/// The key and the model for `kind`: the provider the bot's owner chose, or with none chosen the first that makes it
/// they saved a key for. `None` when none of them has a key.
pub async fn chosen(app: &App, chat: &ChatRow, kind: Media) -> anyhow::Result<Option<(Key, String)>> {
    chosen_for(app, payer(chat), kind).await
}

/// The key and the model for `kind` that `owner`'s keys pay for, as [`chosen`] picks them.
pub async fn chosen_for(app: &App, owner: &str, kind: Media) -> anyhow::Result<Option<(Key, String)>> {
    let saved = media_settings::saved(app, owner, kind).await?;
    for (provider, model) in media_settings::candidates(kind, &saved) {
        let Some((sealed, base_url)) = app.hub.provider_key(owner, provider).await? else {
            // A provider the person chose is the only one tried, so its missing key is named, not every provider's.
            if media_settings::chosen(kind, saved.trim()).is_some() {
                bail!("The key for {provider}, chosen under AI services, is no longer saved; the person adds it again under Settings or clears the choice.");
            }
            continue;
        };
        let secret = app.secrets.open(&sealed, &crate::secrets::provider_bound(owner, provider)).with_context(|| format!("the key for {provider} cannot be read"))?;
        let given = engine::codezal::Provider { id: provider.to_owned(), api_key: secret.clone(), base_url };
        let (_, base, headers) = engine::codezal::endpoint(&given);
        let (base, headers) = if provider == "gemini" { gemini(&base, &secret) } else { (base, headers) };
        return Ok(Some((Key { provider, base, headers, secret }, model)));
    }
    Ok(None)
}

/// Google's own API, which makes pictures and videos, from its OpenAI-compatible address: one level up, and the key in
/// a header of its own rather than as a bearer token.
fn gemini(base: &str, secret: &str) -> (String, Vec<(String, String)>) {
    let native = base.strip_suffix("/openai").unwrap_or(base).to_owned();
    (native, vec![("x-goog-api-key".to_owned(), secret.to_owned())])
}

/// Whether the bot's owner has a key for a provider that would make `kind`, without opening it: for deciding what
/// to offer.
pub async fn offered(app: &App, caller: &Caller, kind: Media) -> bool {
    let Ok(Some(chat)) = app.hub.chat(&caller.chat).await else { return false };
    let owner = payer(&chat);
    let saved = media_settings::saved(app, owner, kind).await.unwrap_or_default();
    for (provider, _) in media_settings::candidates(kind, &saved) {
        if matches!(app.hub.provider_key(owner, provider).await, Ok(Some(_))) {
            return true;
        }
    }
    false
}

/// A chat and one of these tools, and the latest turn it made something in with how many it made.
type Made = HashMap<(String, String), (String, u32)>;

/// What each chat's latest turn has made, by tool. Only the latest turn of a chat is kept, so it does not grow.
static MADE: Mutex<Option<Made>> = Mutex::new(None);

/// Counts one thing `tool` makes in the chat's running turn; an error when the turn has made `max` already.
pub async fn count(app: &App, caller: &Caller, tool: &str, max: u32) -> anyhow::Result<()> {
    let turn = app.hub.running_turn(&caller.chat).await.unwrap_or_default();
    if counted(&caller.chat, tool, &turn, max) {
        Ok(())
    } else {
        bail!("This turn has already made {max} with {tool}; each one is paid for. Ask the person before making more.")
    }
}

fn counted(chat: &str, tool: &str, turn: &str, max: u32) -> bool {
    let mut guard = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = guard.get_or_insert_with(HashMap::new).entry((chat.to_owned(), tool.to_owned())).or_insert_with(|| (turn.to_owned(), 0));
    if entry.0 != turn {
        *entry = (turn.to_owned(), 0);
    }
    if entry.1 >= max {
        return false;
    }
    entry.1 += 1;
    true
}

/// The error a provider answered with, in its words, or its status.
pub fn provider_error(v: &serde_json::Value, status: reqwest::StatusCode) -> String {
    v.pointer("/error/message")
        .and_then(serde_json::Value::as_str)
        .or_else(|| v.get("error").and_then(serde_json::Value::as_str))
        .map_or_else(|| format!("HTTP {status}"), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn a_turn_makes_only_so_many_and_the_next_turn_starts_again() {
        assert!(counted("c", "image_create", "t1", 2));
        assert!(counted("c", "image_create", "t1", 2));
        assert!(!counted("c", "image_create", "t1", 2));
        assert!(counted("c", "video_create", "t1", 2), "each tool counts on its own");
        assert!(counted("c", "image_create", "t2", 2));
    }

    #[test]
    fn gemini_is_asked_at_its_own_api_with_its_own_key_header() {
        let (base, headers) = super::gemini("https://generativelanguage.googleapis.com/v1beta/openai", "k");
        assert_eq!(base, "https://generativelanguage.googleapis.com/v1beta");
        assert_eq!(headers, [("x-goog-api-key".to_owned(), "k".to_owned())]);
    }

}
