//! KolayBi's API: the token a key and a channel give, a request made with it, and why one is refused.

use super::CHANNEL;
use crate::App;
use crate::connections::Row;
use crate::outbound;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use sha2::Digest;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

/// The most one answer may take here, a file as text included.
const ANSWER_MAX: usize = 40 * 1024 * 1024;

/// What a bot is told of a change that no answer settles.
const MAYBE_DONE: &str = "It may have been done: look at the record before trying again.";

/// The tokens given so far, by the connection and what they were given for. KolayBi gives the same one until the key is
/// renewed, so asking before each call would only spend the calls a minute it allows.
static TOKENS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Body {
    None,
    Json(Value),
    Form(Vec<(String, String)>),
}

#[derive(Debug, Clone)]
pub(super) struct Request {
    pub(super) method: Method,
    pub(super) path: String,
    pub(super) query: Vec<(String, String)>,
    pub(super) body: Body,
}

impl Request {
    pub(super) fn get(path: impl Into<String>) -> Request {
        Request { method: Method::GET, path: path.into(), query: Vec::new(), body: Body::None }
    }
}

/// Why KolayBi did not do it.
#[derive(Debug)]
pub(super) enum Refused {
    /// The key or the channel is not taken.
    SignIn(String),
    Said { status: u16, why: String },
    /// No answer came. A change may have been made.
    Lost(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::SignIn(why) => write!(f, "KolayBi does not take the key or the channel: {why} The person connects KolayBi API again in Settings › Connections, with a new key."),
            Refused::Said { why, .. } => write!(f, "KolayBi refused: {why}"),
            Refused::Lost(why) => f.write_str(why),
        }
    }
}

pub(super) struct Api<'a> {
    client: &'a reqwest::Client,
    base: String,
    key: &'a str,
    channel: &'a str,
    /// Which of [`TOKENS`] is this connection's.
    kept: String,
}

impl<'a> Api<'a> {
    pub(super) fn of(app: &'a App, row: &'a Row, key: &'a str) -> Api<'a> {
        let channel = row.secrets.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(CHANNEL)).map_or("", |(_, v)| v.as_str());
        let base = app.connections.kolaybi_api();
        let given = sha2::Sha256::digest(json!([base, key, channel]).to_string().as_bytes());
        Api {
            client: app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner)),
            base,
            key,
            channel,
            kept: format!("{}:{given:x}", row.id),
        }
    }

    /// The token requests are signed with; a new one when `fresh`.
    pub(super) async fn token(&self, fresh: bool) -> Result<String, Refused> {
        let kept = TOKENS.lock().unwrap_or_else(PoisonError::into_inner).get(&self.kept).cloned();
        if let Some(t) = kept.filter(|_| !fresh) {
            return Ok(t);
        }
        let req = self.client.post(format!("{}/access_token", self.base)).header(CHANNEL, self.channel).json(&json!({ "api_key": self.key }));
        let (status, v) = answer(req, false).await?;
        if !status.is_success() {
            let why = refusal(status, &v);
            // Whatever is wrong with this request is wrong with the key or the channel: nothing else is in it.
            return Err(if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
                Refused::Said { status: status.as_u16(), why }
            } else {
                Refused::SignIn(why)
            });
        }
        let token = v.get("data").and_then(Value::as_str).filter(|t| !t.is_empty());
        let token = token.ok_or_else(|| Refused::Said { status: status.as_u16(), why: "it gave no token".into() })?.to_owned();
        let mut kept = TOKENS.lock().unwrap_or_else(PoisonError::into_inner);
        // A key given since takes the place of the connection's old one.
        let own = self.kept.split(':').next().unwrap_or_default();
        kept.retain(|k, _| k.split(':').next() != Some(own));
        kept.insert(self.kept.clone(), token.clone());
        Ok(token)
    }

    pub(super) async fn ask(&self, request: &Request) -> Result<Value, Refused> {
        let token = self.token(false).await?;
        let (mut status, mut v) = self.send(request, &token).await?;
        // Refused for its sign-in, the request did nothing, so it is safe to make again with a new token.
        if status == StatusCode::UNAUTHORIZED {
            let token = self.token(true).await?;
            (status, v) = self.send(request, &token).await?;
        }
        if status.is_success() && v.get("success").and_then(Value::as_bool) != Some(false) {
            return Ok(v);
        }
        let why = refusal(status, &v);
        // A server's own trouble, or a gateway's that waited no longer, can come after the change was made.
        if status.is_server_error() && request.method != Method::GET {
            return Err(Refused::Lost(format!("KolayBi answered {}: {why} {MAYBE_DONE}", status.as_u16())));
        }
        Err(if status == StatusCode::UNAUTHORIZED { Refused::SignIn(why) } else { Refused::Said { status: status.as_u16(), why } })
    }

    async fn send(&self, request: &Request, token: &str) -> Result<(StatusCode, Value), Refused> {
        let mut url: reqwest::Url = format!("{}/{}", self.base, request.path).parse().map_err(|e| Refused::Lost(format!("not an address: {e}")))?;
        if !request.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&request.query);
        }
        let mut req = self.client.request(request.method.clone(), url).header(CHANNEL, self.channel);
        req = req.header("Accept", "application/json").bearer_auth(token);
        req = match &request.body {
            Body::None => req,
            Body::Json(v) => req.json(v),
            Body::Form(f) => req.form(f),
        };
        answer(req, request.method != Method::GET).await
    }
}

/// The answer to `req`. When none comes to a request that `changes`, the bot is told not to just repeat it.
async fn answer(req: reqwest::RequestBuilder, changes: bool) -> Result<(StatusCode, Value), Refused> {
    let lost = |why: String| Refused::Lost(if changes { format!("{why} {MAYBE_DONE}") } else { why });
    let mut resp = req.send().await.map_err(|e| {
        let never_went = e.is_connect();
        let why = format!("KolayBi cannot be reached: {}.", outbound::why(e));
        if never_went { Refused::Lost(why) } else { lost(why) }
    })?;
    let status = resp.status();
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| lost(format!("KolayBi's answer broke off: {}.", outbound::why(e))))? {
        if out.len() + chunk.len() > ANSWER_MAX {
            return Err(lost(format!("KolayBi's answer is larger than {} MB.", ANSWER_MAX >> 20)));
        }
        out.extend_from_slice(&chunk);
    }
    match serde_json::from_slice(&out) {
        Ok(v) => Ok((status, v)),
        // Nothing, or a page of the network's rather than an answer.
        Err(_) if !status.is_success() || out.is_empty() => Ok((status, Value::Null)),
        Err(_) => Err(lost("KolayBi gave an answer that cannot be read.".into())),
    }
}

/// Why KolayBi refused, in its own words, with each field it found wrong and what helps.
fn refusal(status: StatusCode, v: &Value) -> String {
    let said = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let mut why = said("message").or(said("description")).unwrap_or(status.canonical_reason().unwrap_or("no reason given")).to_owned();
    if let Some(more) = said("description").filter(|d| *d != why) {
        why = format!("{why} {more}");
    }
    if let Some(fields) = v.get("data").and_then(Value::as_object) {
        for (field, wrong) in fields {
            let words = match wrong {
                Value::String(s) => s.clone(),
                Value::Array(a) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
                other => other.to_string(),
            };
            why.push_str(&format!(" {field}: {words}"));
        }
    }
    let helps = match status {
        StatusCode::PAYMENT_REQUIRED => " (KolayBi's subscription does not cover it.)",
        StatusCode::FORBIDDEN => " (The user whose key this is may not do it in KolayBi.)",
        StatusCode::TOO_MANY_REQUESTS => " (Too many requests; try again in a minute.)",
        _ => "",
    };
    format!("{why}{helps}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_which_field_and_what_helps() {
        let v = json!({ "data": { "vault_id": ["Kasa zorunludur."] }, "code": 10400, "message": "Geçersiz istek.", "description": "Geçersiz istek." });
        assert_eq!(refusal(StatusCode::BAD_REQUEST, &v), "Geçersiz istek. vault_id: Kasa zorunludur.");
        assert!(refusal(StatusCode::FORBIDDEN, &Value::Null).contains("may not do it"));
    }
}
