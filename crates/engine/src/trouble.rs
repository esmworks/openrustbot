//! What kind of trouble ended a failed turn, so the server can act on it (move to a backup account, try another
//! model) instead of showing every failure alike. An engine that knows more than its error text says (Claude names
//! the limit and when it resets) sends an [`crate::Event::Trouble`] just before the turn ends; for every other engine
//! the server classifies the text of the failure.

use serde_json::Value;

/// Why a turn failed, as far as it can be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The account used up an allowance (a plan window, a rate limit, a request quota).
    Limit,
    /// The account's credential is refused.
    Auth,
    /// The account has no credit or its billing is stopped.
    Billing,
    /// The provider is overloaded or briefly unavailable; the same request may pass a little later.
    Overloaded,
    /// The model is gone or the account has no access to it.
    ModelGone,
    /// The provider could not be reached: the connection failed before any answer.
    Network,
    Other,
}

impl Kind {
    /// Whether another account of the same engine may do what this one could not.
    pub fn is_about_account(self) -> bool {
        matches!(self, Kind::Limit | Kind::Auth | Kind::Billing)
    }

    /// Whether a second model may answer where the first could not.
    pub fn allows_fallback(self) -> bool {
        !matches!(self, Kind::Other)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trouble {
    pub kind: Kind,
    /// When a limit lifts, in Unix seconds, when the engine said.
    pub resets_at: Option<i64>,
}

impl Trouble {
    pub fn of(kind: Kind) -> Self {
        Trouble { kind, resets_at: None }
    }
}

/// Whether `text` says that a connection reached its age, or closed before the question was sent: the account has room
/// and the provider is there, and another connection answers.
pub fn connection_spent(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["websocket_connection_limit_reached", "no response.create frame"].iter().any(|n| lower.contains(n))
}

/// What a provider says of an account it closed or shut out of the service, as Google does for a breach of its terms.
/// No status number comes with some of these texts, and another account may still answer.
const CLOSED_ACCOUNT: &[&str] = &[
    "disabled in this account",
    "account has been disabled",
    "account has been deactivated",
    "account has been suspended",
    "account_deactivated",
    "organization has been disabled",
];

/// The kind of failure `text` (an engine's error) describes. Matched on words the providers use, because the
/// engines other than Claude give nothing but the text.
pub fn classify(text: &str) -> Trouble {
    let lower = text.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    // A bare status number counts only as a whole word, so a port or an id holding it does not.
    let status = |codes: &[&str]| lower.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| codes.contains(&w));
    let kind = if lower.contains("model") && has(&["not found", "does not exist", "not_found", "no access to", "decommissioned", "deprecated"]) || has(&["model_not_found"]) {
        Kind::ModelGone
    } else if connection_spent(text) {
        Kind::Network
    } else if status(&["429"]) || has(&["rate limit", "rate_limit", "rate-limit", "too many requests", "usage limit", "hit your limit", "limit reached", "resource_exhausted"]) {
        Kind::Limit
    } else if has(&["credit balance", "billing", "quota", "payment required", "insufficient_funds", "out of credits", "add a payment method"]) || lower.contains("credits") && has(&["run out of", "ran out of"]) || status(&["402"]) {
        Kind::Billing
    } else if status(&["401", "403"]) || has(&["invalid api key", "invalid x-api-key", "invalid_api_key", "authentication", "unauthorized", "not logged in", "not signed in", "please run /login", "oauth token has expired", "token has been revoked"]) || has(CLOSED_ACCOUNT) {
        Kind::Auth
    } else if status(&["529", "503", "502", "504"]) || has(&["overloaded", "service unavailable", "temporarily unavailable", "bad gateway", "gateway timeout"]) {
        Kind::Overloaded
    } else if lower.contains("model") && (status(&["410"]) || has(&["no longer available", "no longer supported"])) {
        Kind::ModelGone
    } else if has(&[
        "error sending request",
        "connection refused",
        "connection reset",
        "econnrefused",
        "econnreset",
        "etimedout",
        "enotfound",
        "eai_again",
        "dns error",
        "failed to lookup address",
        "could not resolve host",
        "getaddrinfo",
        "network is unreachable",
        "socket hang up",
        "fetch failed",
        "unable to connect",
        "connection timed out",
        "connect timeout",
    ]) {
        Kind::Network
    } else {
        Kind::Other
    };
    Trouble::of(kind)
}

/// The kind a provider's HTTP status says, for the engines that report one.
pub fn from_status(status: u64) -> Option<Kind> {
    match status {
        429 => Some(Kind::Limit),
        401 | 403 => Some(Kind::Auth),
        402 => Some(Kind::Billing),
        529 | 503 | 502 | 504 => Some(Kind::Overloaded),
        410 => Some(Kind::ModelGone),
        _ => None,
    }
}

/// A Claude `rate_limit_event`'s `rate_limit_info`, when it says requests are refused now: its top-level status is
/// `rejected` and paid extra usage does not cover the overflow. A rejected window alone, a warning, or a refusal that
/// extra usage absorbs is no failure.
pub fn rejection(info: &Value) -> Option<Trouble> {
    if info["status"].as_str() != Some("rejected") || info["isUsingOverage"].as_bool() == Some(true) {
        return None;
    }
    if matches!(info["overageStatus"].as_str(), Some("allowed" | "allowed_warning")) {
        return None;
    }
    Some(Trouble { kind: Kind::Limit, resets_at: info["resetsAt"].as_i64().filter(|t| *t > 0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(text: &str) -> Kind {
        classify(text).kind
    }

    #[test]
    fn known_error_texts_are_told_apart() {
        assert_eq!(kind("HTTP 429 Too Many Requests"), Kind::Limit);
        assert_eq!(kind("Rate limit exceeded, retry in 20s"), Kind::Limit);
        assert_eq!(kind("usage limit reached: try later"), Kind::Limit);
        assert_eq!(kind("You've hit your limit · resets 3pm"), Kind::Limit);
        assert_eq!(kind("Internal error (provider.rate-limit): all keys are paused"), Kind::Limit);
        assert_eq!(kind("websocket_connection_limit_reached: Responses websocket connection limit reached (60 minutes)"), Kind::Network, "a connection's age is no account's limit");
        assert_eq!(kind("Overloaded"), Kind::Overloaded);
        assert_eq!(kind("API Error: 529 overloaded_error"), Kind::Overloaded);
        assert_eq!(kind("401 Unauthorized: invalid x-api-key"), Kind::Auth);
        assert_eq!(kind("Invalid API key · Please run /login"), Kind::Auth);
        assert_eq!(kind("403 forbidden"), Kind::Auth);
        assert_eq!(kind("Your credit balance is too low to access the API"), Kind::Billing);
        assert_eq!(kind("You exceeded your current quota, check your billing details"), Kind::Billing);
        assert_eq!(kind("You've run out of your included AI credits for the month"), Kind::Billing);
        assert_eq!(kind("Add a payment method to continue"), Kind::Billing);
        assert_eq!(kind("The model `gpt-9` does not exist"), Kind::ModelGone);
        assert_eq!(kind("model: claude-x not found"), Kind::ModelGone);
        assert_eq!(kind("502 Bad Gateway"), Kind::Overloaded);
        assert_eq!(kind("upstream error: gateway timeout"), Kind::Overloaded);
        assert_eq!(kind("410 Gone: model gpt-4-0314"), Kind::ModelGone);
        assert_eq!(kind("410 Gone"), Kind::Other, "a 410 that names no model is not one");
        assert_eq!(kind("Node 16 is no longer supported"), Kind::Other);
        assert_eq!(kind("This model is no longer available"), Kind::ModelGone);
        assert_eq!(kind("error sending request for url (https://api.openai.com/v1/responses)"), Kind::Network);
        assert_eq!(kind("TypeError: fetch failed (cause: getaddrinfo ENOTFOUND api.anthropic.com)"), Kind::Network);
        assert_eq!(kind("connect ECONNREFUSED 127.0.0.1:11434"), Kind::Network);
        assert_eq!(from_status(502), Some(Kind::Overloaded));
        assert_eq!(from_status(410), Some(Kind::ModelGone));
    }

    #[test]
    fn an_account_its_provider_closed_is_the_accounts_trouble() {
        assert_eq!(kind("This service has been disabled in this account for violation of Terms of Service."), Kind::Auth);
        assert_eq!(kind("This organization has been disabled."), Kind::Auth);
        assert_eq!(kind("Your account has been deactivated, please check your email"), Kind::Auth);
        // Something else switched off, or an account that only comes up, is not that.
        assert_eq!(kind("The browser tool is disabled for this bot"), Kind::Other);
        assert_eq!(kind("The account has been read; two rows are missing"), Kind::Other);
        assert_eq!(kind("The service was stopped: this step is disabled"), Kind::Other);
    }

    #[test]
    fn ordinary_failures_stay_other() {
        assert_eq!(kind("The script was asked to fail."), Kind::Other);
        assert_eq!(kind("The agent stopped unexpectedly: broken pipe"), Kind::Other);
        assert_eq!(kind("file /tmp/x does not exist"), Kind::Other);
        assert_eq!(kind("The script ran out of memory"), Kind::Other);
        // A number that only contains a status code is not that status.
        assert_eq!(kind("listening on port 14290"), Kind::Other);
        assert_eq!(kind("This turn reached its limit of $1 a turn"), Kind::Other);
    }

    #[test]
    fn only_a_rejected_status_without_extra_usage_is_a_limit() {
        let info = |v: Value| rejection(&v);
        let rejected = serde_json::json!({"status": "rejected", "resetsAt": 1796350200, "rateLimitType": "five_hour", "overageStatus": "rejected", "isUsingOverage": false});
        assert_eq!(info(rejected.clone()), Some(Trouble { kind: Kind::Limit, resets_at: Some(1796350200) }));
        // The recorded 2.1.354 shape of an event that is not a failure.
        let allowed = serde_json::json!({"status": "allowed", "resetsAt": 1796350200, "rateLimitType": "five_hour", "overageStatus": "rejected", "overageDisabledReason": "out_of_credits", "isUsingOverage": false});
        assert_eq!(info(allowed), None);
        assert_eq!(info(serde_json::json!({"status": "allowed_warning"})), None);
        let mut covered = rejected.clone();
        covered["overageStatus"] = "allowed".into();
        assert_eq!(info(covered), None);
        let mut using = rejected;
        using["isUsingOverage"] = true.into();
        assert_eq!(info(using), None);
    }
}
