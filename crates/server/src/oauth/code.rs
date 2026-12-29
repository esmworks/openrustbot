//! Signing in with a code (OAuth's device authorization, RFC 8628): the service gives a short code, the person enters
//! it on the service's page on any device, and this server asks until the service says they did. Nothing comes back to
//! an address of this server, so it works on one that no browser can reach.

use super::{State, Unreachable, check_endpoint, take, token_call};
use anyhow::Context;
use serde_json::Value;
use std::time::Duration;

/// The grant a code is traded with.
pub(super) const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// How long a code may be entered at most, whatever the service says.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// How often the service is asked: what it says, within these.
const SOONEST: Duration = Duration::from_secs(1);
const SLOWEST: Duration = Duration::from_secs(60);
/// How often it is asked when it does not say (RFC 8628, 3.2), and how much longer after it says it is asked too often.
const USUAL: Duration = Duration::from_secs(5);

/// The authorization server has no sign-in with a code.
#[derive(Debug)]
pub struct NotOffered;

impl std::fmt::Display for NotOffered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the authorization server offers no sign-in with a code")
    }
}

impl std::error::Error for NotOffered {}

/// A code the person enters at `url`, and the one the server asks with, which only it holds.
pub struct Code {
    device: String,
    pub code: String,
    pub url: String,
    pub lasts: Duration,
    pub every: Duration,
}

/// Why no sign-in came of a code.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// It was not entered in time.
    Late,
    /// The person turned the sign-in down at the service.
    Declined,
    /// The person's app is not set to sign in with codes.
    Disabled,
    /// The service does not know the client id.
    Client,
    /// Another reason, in the service's words.
    Other(String),
}

impl Refused {
    fn of(error: Option<&str>, text: String) -> Refused {
        match error {
            Some("expired_token" | "code_expired" | "token_expired") => Refused::Late,
            Some("access_denied") => Refused::Declined,
            Some("device_flow_disabled") => Refused::Disabled,
            // GitHub answers an unknown client id with a page not found, which names no error code of OAuth's.
            Some("Not Found") => Refused::Client,
            Some(e) if super::unknown_client(e) => Refused::Client,
            _ => Refused::Other(text),
        }
    }
}

/// What the service said when asked whether the code was entered.
#[derive(Debug, PartialEq)]
pub enum Asked {
    /// The tokens are in the state.
    Signed,
    NotYet,
    /// Not yet, and to be asked only this often from now on.
    Slower(Duration),
    Refused(Refused),
}

/// Asks for a code. The outer error is a server that cannot be reached or answers nonsense.
pub async fn begin(client: &reqwest::Client, state: &State, private_allowed: bool) -> anyhow::Result<Result<Code, Refused>> {
    let endpoint = state.code_endpoint.as_deref().ok_or(NotOffered)?;
    let mut form = Vec::new();
    if !state.resource.is_empty() {
        form.push(("resource", state.resource.clone()));
    }
    if let Some(scope) = &state.scope {
        form.push(("scope", scope.clone()));
    }
    let v = match token_call(client, state, endpoint, &form, state.secret_basic).await? {
        Ok(v) => v,
        Err(r) => return Ok(Err(Refused::of(r.error.as_deref(), r.text))),
    };
    let text = |name: &str| v.get(name).and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned);
    let code = text("user_code").context("the authorization server gave no code")?;
    if code.chars().count() > 40 || code.chars().any(char::is_control) {
        anyhow::bail!("the authorization server gave a code that cannot be shown");
    }
    let url = text("verification_uri").context("the authorization server does not say where the code is entered")?;
    check_endpoint(&url, private_allowed)?;
    let seconds = |name: &str| v.get(name).and_then(Value::as_u64).map(Duration::from_secs);
    Ok(Ok(Code {
        device: text("device_code").context("the authorization server gave no device code")?,
        code,
        url,
        lasts: seconds("expires_in").unwrap_or(LONGEST).min(LONGEST),
        every: seconds("interval").unwrap_or(USUAL).clamp(SOONEST, SLOWEST),
    }))
}

/// Asks once whether the person entered the code; the tokens then go into `state`. A server that gives no answer is
/// asked less often (RFC 8628, 3.5) and says nothing of the code.
pub async fn ask(client: &reqwest::Client, state: &mut State, code: &Code, every: Duration) -> anyhow::Result<Asked> {
    let mut form = vec![("grant_type", GRANT.to_owned()), ("device_code", code.device.clone())];
    if !state.resource.is_empty() {
        form.push(("resource", state.resource.clone()));
    }
    let answer = match token_call(client, state, &state.token_endpoint, &form, state.secret_basic).await {
        Ok(answer) => answer,
        Err(e) if e.downcast_ref::<Unreachable>().is_some() => {
            tracing::info!("asking whether a sign-in's code was entered: {e:#}");
            return Ok(Asked::Slower((every * 2).min(SLOWEST)));
        }
        Err(e) => return Err(e),
    };
    match answer {
        Ok(v) => take(state, &v).map(|()| Asked::Signed),
        Err(r) => Ok(match r.error.as_deref() {
            Some("authorization_pending") => Asked::NotYet,
            Some("slow_down") => Asked::Slower((every + USUAL).min(SLOWEST)),
            error => Asked::Refused(Refused::of(error, r.text)),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::Refused;

    #[test]
    fn a_refusal_the_person_can_mend_is_told_apart() {
        let of = |e: &str| Refused::of(Some(e), "words".into());
        assert_eq!(of("device_flow_disabled"), Refused::Disabled);
        assert_eq!(of("incorrect_client_credentials"), Refused::Client);
        assert_eq!(of("access_denied"), Refused::Declined);
        assert_eq!(of("expired_token"), Refused::Late);
        assert_eq!(of("server_said_no"), Refused::Other("words".into()));
    }
}
