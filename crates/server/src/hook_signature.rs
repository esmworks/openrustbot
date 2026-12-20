//! A routine's webhook signed by its sender: the person gives the routine the secret the sender signs with, and a call
//! whose signature does not hold is refused. GitHub, Stripe, Standard Webhooks (GitLab's signing token among them),
//! GitLab's secret token, Shopify, Linear, Sentry, PagerDuty, Calendly and Typeform are read as their senders write
//! them, and a plain HMAC-SHA256 of the body in hex as most others do. A delivery sent again runs once: a signed one
//! is known by what its sender signed (its id, or the signature), so someone who saw a call cannot send it again as a
//! new one by writing a header anew.

use axum::http::HeaderMap;
use base64::Engine as _;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::Mutex;

/// How far a signed time may be from now: older signatures could be a call sent again by someone who saw it.
const SKEW_SECS: i64 = 5 * 60;
/// How long a delivery's id is remembered.
const REMEMBER_MS: i64 = 24 * 60 * 60 * 1000;

fn mac(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let Ok(mut m) = Hmac::<Sha256>::new_from_slice(key) else { return vec![] };
    for p in parts {
        m.update(p);
    }
    m.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim)
}

/// How a call's signature held, and what tells this delivery from another: what the sender signed, which a call sent
/// again by someone else carries unchanged, never a header they could write anew.
#[derive(Debug, Clone, PartialEq)]
pub enum Proof {
    /// Signed: the delivery's own id when the sender signs one, else the signature itself, the same in every copy.
    Signed(String),
    /// GitLab's secret token, which is the secret itself and signs nothing: only the sender's own id tells copies apart.
    Token,
}

/// How `body` was signed with `secret`, in one of the ways senders sign, at `now_s` (Unix seconds); none when it was
/// not.
pub fn holds(secret: &str, headers: &HeaderMap, body: &[u8], now_s: i64) -> Option<Proof> {
    let fresh = |t: &str| t.parse::<i64>().is_ok_and(|t| (now_s - t).abs() <= SKEW_SECS);
    let signed = |id: &str| Some(Proof::Signed(id.chars().take(200).collect()));
    // GitHub, and the many that sign the same way: `sha256=<hex>` of the body.
    for name in ["x-hub-signature-256", "x-signature-256", "x-signature", "x-webhook-signature"] {
        if let Some(given) = header(headers, name) {
            let given = given.strip_prefix("sha256=").unwrap_or(given).to_ascii_lowercase();
            if same(given.as_bytes(), hex(&mac(secret.as_bytes(), &[body])).as_bytes()) {
                return signed(&given);
            }
        }
    }
    // Linear, Sentry: the same hex of the body without a prefix. Linear writes the time in milliseconds in the body it
    // signs (`webhookTimestamp`); the time in its header is not signed, so anyone could write it anew.
    for name in ["linear-signature", "sentry-hook-signature"] {
        if let Some(given) = header(headers, name) {
            let given = given.to_ascii_lowercase();
            let sent_ms = serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|v| v.get("webhookTimestamp").and_then(serde_json::Value::as_i64));
            let on_time = sent_ms.is_none_or(|ms| (now_s * 1000 - ms).abs() <= SKEW_SECS * 1000);
            if on_time && same(given.as_bytes(), hex(&mac(secret.as_bytes(), &[body])).as_bytes()) {
                return signed(&given);
            }
        }
    }
    // PagerDuty: `v1=<hex>`, more than one while a secret is being changed.
    if let Some(given) = header(headers, "x-pagerduty-signature") {
        let want = hex(&mac(secret.as_bytes(), &[body]));
        if given.split(',').filter_map(|s| s.trim().strip_prefix("v1=")).any(|s| same(s.as_bytes(), want.as_bytes())) {
            return signed(&want);
        }
    }
    // Shopify: base64 of the body's HMAC; Typeform the same after `sha256=`.
    for name in ["x-shopify-hmac-sha256", "typeform-signature"] {
        if let Some(given) = header(headers, name) {
            let want = base64::engine::general_purpose::STANDARD.encode(mac(secret.as_bytes(), &[body]));
            if same(given.strip_prefix("sha256=").unwrap_or(given).as_bytes(), want.as_bytes()) {
                return signed(&want);
            }
        }
    }
    // GitLab's secret token: not a signature, the secret itself, sent as it is.
    if let Some(given) = header(headers, "x-gitlab-token")
        && !secret.is_empty()
        && same(given.as_bytes(), secret.as_bytes())
    {
        return Some(Proof::Token);
    }
    // Stripe and Calendly: `t=<time>,v1=<hex>` of "<time>.<body>".
    for name in ["stripe-signature", "calendly-webhook-signature"] {
        let Some(given) = header(headers, name) else { continue };
        let fields: Vec<(&str, &str)> = given.split(',').filter_map(|f| f.trim().split_once('=')).collect();
        if let Some((_, t)) = fields.iter().find(|(k, _)| *k == "t")
            && fresh(t)
        {
            let want = hex(&mac(secret.as_bytes(), &[t.as_bytes(), b".", body]));
            if fields.iter().any(|(k, v)| *k == "v1" && same(v.as_bytes(), want.as_bytes())) {
                // Stripe names the event in the body it signs; Calendly names none, so its signature stands for it.
                let named = (name == "stripe-signature").then(|| serde_json::from_slice::<serde_json::Value>(body).ok()).flatten();
                let id = named.as_ref().and_then(|v| v.get("id")).and_then(serde_json::Value::as_str).map(|id| format!("stripe:{id}"));
                return signed(&id.unwrap_or(want));
            }
        }
    }
    // Standard Webhooks (Svix and others): `v1,<base64>` of "<id>.<time>.<body>", with a `whsec_` secret in base64.
    if let (Some(id), Some(t), Some(given)) = (header(headers, "webhook-id"), header(headers, "webhook-timestamp"), header(headers, "webhook-signature"))
        && fresh(t)
    {
        let key = secret.strip_prefix("whsec_").and_then(|k| base64::engine::general_purpose::STANDARD.decode(k).ok()).unwrap_or_else(|| secret.as_bytes().to_vec());
        let want = base64::engine::general_purpose::STANDARD.encode(mac(&key, &[id.as_bytes(), b".", t.as_bytes(), b".", body]));
        if given.split(' ').filter_map(|s| s.strip_prefix("v1,")).any(|s| same(s.as_bytes(), want.as_bytes())) {
            return signed(id);
        }
    }
    None
}

/// The kind of event a sender names in a header rather than in the body (GitHub, GitLab, Shopify, Sentry), which a
/// filter reads as `event` when the body has none.
pub fn event_header(headers: &HeaderMap) -> Option<String> {
    ["x-github-event", "x-gitlab-event", "x-shopify-topic", "sentry-hook-resource"]
        .iter()
        .find_map(|h| headers.get(*h).and_then(|v| v.to_str().ok()))
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// What a call holds at `field`, its sender's event header standing in for an `event` its body lacks.
pub fn call_values(body: &[u8], event: Option<&str>, field: &str) -> Vec<String> {
    let found = values(body, field);
    match event {
        Some(e) if found.is_empty() && field == "event" => vec![e.to_owned()],
        _ => found,
    }
}

/// The id a sender gives a delivery, which it keeps when it sends the delivery again: what it signed when the call's
/// signature held ([`Proof::Signed`]), else what its headers or body name, which is all an unsigned call has.
pub fn delivery_of(proof: Option<&Proof>, headers: &HeaderMap, body: &[u8]) -> Option<String> {
    match proof {
        Some(Proof::Signed(id)) => Some(id.clone()),
        _ => delivery(headers, body),
    }
}

/// The id a sender names a delivery by, in its headers or body, signed or not.
pub fn delivery(headers: &HeaderMap, body: &[u8]) -> Option<String> {
    // GitLab sends `idempotency-key`, PagerDuty `x-webhook-id`; each stays the same when a delivery is sent again.
    for name in ["x-github-delivery", "webhook-id", "idempotency-key", "x-shopify-webhook-id", "linear-delivery", "x-webhook-id", "x-delivery-id", "x-request-id"] {
        if let Some(id) = header(headers, name).filter(|i| !i.is_empty()) {
            return Some(id.chars().take(200).collect());
        }
    }
    // Stripe names the event in its body; Typeform the answer it sends, which is the same in every attempt.
    let in_body = if headers.contains_key("stripe-signature") {
        "/id"
    } else if headers.contains_key("typeform-signature") {
        "/form_response/token"
    } else {
        return None;
    };
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    v.pointer(in_body).and_then(serde_json::Value::as_str).map(|i| i.chars().take(200).collect())
}

/// The values of a webhook body's field for a filter: by dotted path in a JSON body (every item of a list on the way),
/// or the whole body as `body` when it is not JSON.
pub fn values(body: &[u8], field: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else {
        return if field == "body" { vec![String::from_utf8_lossy(body).into_owned()] } else { vec![] };
    };
    // A filter's fields are in small letters, so a key is found whatever its letters.
    let mut at = vec![&v];
    for part in field.split('.') {
        at = at
            .into_iter()
            .flat_map(|x| match x {
                serde_json::Value::Array(items) => items.iter().filter_map(|i| get(i, part)).collect::<Vec<_>>(),
                other => get(other, part).into_iter().collect(),
            })
            .collect();
    }
    at.into_iter()
        .flat_map(|x| match x {
            serde_json::Value::Array(items) => items.iter().collect::<Vec<_>>(),
            other => vec![other],
        })
        .filter_map(|x| match x {
            serde_json::Value::Null => None,
            serde_json::Value::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        })
        .collect()
}

/// A key of `x`, whatever its letters.
fn get<'a>(x: &'a serde_json::Value, part: &str) -> Option<&'a serde_json::Value> {
    x.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(part)).map(|(_, v)| v)
}

/// The deliveries seen lately, by routine and id.
#[derive(Default)]
pub struct Seen(Mutex<HashMap<(String, String), i64>>);

impl Seen {
    /// Notes the delivery `id` to `routine` at `now_ms`; false when it came before.
    pub fn first(&self, routine: &str, id: &str, now_ms: i64) -> bool {
        let mut map = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, at| now_ms - *at < REMEMBER_MS);
        let key = (routine.to_owned(), id.to_owned());
        if map.contains_key(&key) {
            return false;
        }
        // Many ids from a busy sender are kept within bounds by dropping the oldest.
        if map.len() >= 10_000
            && let Some(oldest) = map.iter().min_by_key(|(_, at)| **at).map(|(k, _)| k.clone())
        {
            map.remove(&oldest);
        }
        map.insert(key, now_ms);
        true
    }

    /// Forgets the delivery `id` to `routine`: it was not taken, so the sender's next try of it is a new one.
    pub fn forget(&self, routine: &str, id: &str) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&(routine.to_owned(), id.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn with(pairs: &[(&'static str, String)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn signatures_hold_as_each_sender_writes_them_and_never_with_another_secret() {
        let body = br#"{"id":"evt_1","action":"opened"}"#;
        let now = 1_800_000_000;
        let github = with(&[("x-hub-signature-256", format!("sha256={}", hex(&mac(b"s3cret", &[body]))))]);
        assert!(holds("s3cret", &github, body, now).is_some());
        assert!(holds("other", &github, body, now).is_none());
        assert!(holds("s3cret", &github, b"changed", now).is_none());

        let t = now.to_string();
        let stripe = with(&[("stripe-signature", format!("t={t},v1={}", hex(&mac(b"whsec_x", &[t.as_bytes(), b".", body]))))]);
        assert!(holds("whsec_x", &stripe, body, now).is_some());
        assert!(holds("whsec_x", &stripe, body, now + 600).is_none(), "an old signature is not taken");

        let key = b"0123456789abcdef";
        let secret = format!("whsec_{}", base64::engine::general_purpose::STANDARD.encode(key));
        let sig = base64::engine::general_purpose::STANDARD.encode(mac(key, &[b"msg_1", b".", t.as_bytes(), b".", body]));
        let standard = with(&[("webhook-id", "msg_1".into()), ("webhook-timestamp", t.clone()), ("webhook-signature", format!("v0,zzz v1,{sig}"))]);
        assert!(holds(&secret, &standard, body, now).is_some());
        assert_eq!(delivery(&standard, body).as_deref(), Some("msg_1"));
        // A call sent again with an id of the sender's kind written anew is still the delivery it signed.
        let mut again = standard.clone();
        again.insert("x-request-id", HeaderValue::from_static("fresh-1"));
        let proof = holds(&secret, &again, body, now);
        assert_eq!(delivery_of(proof.as_ref(), &again, body).as_deref(), Some("msg_1"));
        let mut stripe_again = stripe.clone();
        stripe_again.insert("x-github-delivery", HeaderValue::from_static("fresh-2"));
        let proof = holds("whsec_x", &stripe_again, body, now);
        assert_eq!(delivery_of(proof.as_ref(), &stripe_again, body).as_deref(), Some("stripe:evt_1"));
        let mut github_again = github.clone();
        github_again.insert("x-github-delivery", HeaderValue::from_static("fresh-3"));
        let (first, second) = (holds("s3cret", &github, body, now), holds("s3cret", &github_again, body, now));
        assert_eq!(delivery_of(first.as_ref(), &github, body), delivery_of(second.as_ref(), &github_again, body), "the same signed body is the same delivery");
        assert_eq!(delivery(&stripe, body).as_deref(), Some("evt_1"));
        assert!(holds("s3cret", &HeaderMap::new(), body, now).is_none(), "an unsigned call does not hold");
    }

    #[test]
    fn each_further_sender_s_signature_holds_as_it_writes_it() {
        let body = br#"{"event_id":"e1","form_response":{"token":"tok-1"}}"#;
        let now = 1_800_000_000;
        let (hexed, based) = (hex(&mac(b"k", &[body])), base64::engine::general_purpose::STANDARD.encode(mac(b"k", &[body])));
        let ms = (now * 1000).to_string();
        for h in [
            with(&[("linear-signature", hexed.clone()), ("linear-timestamp", ms.clone())]),
            with(&[("sentry-hook-signature", hexed.clone())]),
            with(&[("x-pagerduty-signature", format!("v1=00ff,v1={hexed}"))]),
            with(&[("x-shopify-hmac-sha256", based.clone())]),
            with(&[("typeform-signature", format!("sha256={based}"))]),
            with(&[("x-gitlab-token", "k".into())]),
        ] {
            assert!(holds("k", &h, body, now).is_some(), "{h:?}");
            assert!(holds("other", &h, body, now).is_none(), "{h:?}");
        }
        let old = format!(r#"{{"webhookTimestamp":{}}}"#, (now - 600) * 1000);
        let old_sig = hex(&mac(b"k", &[old.as_bytes()]));
        let rewritten = with(&[("linear-signature", old_sig), ("linear-timestamp", (now * 1000).to_string())]);
        assert!(holds("k", &rewritten, old.as_bytes(), now).is_none(), "an old Linear call, its unsigned header written anew");
        assert!(holds("", &with(&[("x-gitlab-token", String::new())]), body, now).is_none(), "an empty token is no token");
        let t = now.to_string();
        let calendly = with(&[("calendly-webhook-signature", format!("t={t},v1={}", hex(&mac(b"k", &[t.as_bytes(), b".", body]))))]);
        assert!(holds("k", &calendly, body, now).is_some());
        assert!(holds("k", &calendly, body, now + 600).is_none());
        assert_eq!(delivery(&with(&[("typeform-signature", based)]), body).as_deref(), Some("tok-1"));
        assert_eq!(delivery(&with(&[("x-shopify-webhook-id", "s-1".into())]), body).as_deref(), Some("s-1"));
        assert_eq!(delivery(&with(&[("idempotency-key", "g-1".into()), ("x-gitlab-token", "k".into())]), body).as_deref(), Some("g-1"));
    }

    #[test]
    fn a_filter_reads_a_json_body_by_dotted_path_and_plain_words_as_body() {
        let body = br#"{"action":"opened","pull_request":{"base":{"ref":"main"},"labels":[{"name":"bug"},{"name":"ui"}]},"n":3}"#;
        let pass = |f: &str| crate::routine_filter::passes(f, |field| values(body, field));
        assert!(pass("action=opened\npull_request.base.ref=main"));
        assert!(!pass("action=closed"));
        assert!(pass("pull_request.labels.name=ui") && !pass("pull_request.labels.name!=bug"));
        assert!(pass("n=3") && !pass("missing"));
        assert!(crate::routine_filter::passes("data.object.status=paid", |f| values(br#"{"data":{"Object":{"Status":"paid"}}}"#, f)));
        assert!(crate::routine_filter::passes("body~=deploy", |f| values(b"deploy finished", f)));
    }

    #[test]
    fn a_delivery_sent_again_is_seen_once() {
        let seen = Seen::default();
        assert!(seen.first("r", "d1", 0));
        assert!(!seen.first("r", "d1", 1000));
        assert!(seen.first("r2", "d1", 1000));
        assert!(seen.first("r", "d1", REMEMBER_MS + 1));
    }
}
