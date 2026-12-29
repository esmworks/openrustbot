//! Signing in to a remote MCP server with OAuth 2.1, as its authorization spec asks of a client.
//!
//! Discovery: the protected resource metadata (from the `resource_metadata` of the server's 401, else its
//! well-known addresses), then the authorization server's metadata (OAuth, then OpenID, in the spec's order).
//! The client is the person's own app when they gave one, otherwise one registered dynamically. The sign-in uses
//! PKCE (S256) and names the MCP server as the `resource`. Every address learned this way is checked like the
//! server's own: https unless the owner reaches a private one, and never followed through a redirect.

use crate::outbound::{self, Outbound};
use anyhow::{Context, bail};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Digest;
use std::time::{Duration, Instant};

pub mod code;

/// Where to sign in and how, as found for one MCP server, with the client and the tokens once there are some.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct State {
    /// The MCP server as the sign-in names it (`resource`); empty for a provider that takes no such name.
    pub resource: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    /// Where a sign-in with a code is begun, for a server that has it.
    #[serde(default)]
    pub code_endpoint: Option<String>,
    /// The scopes asked for; none leaves them to the server.
    #[serde(default)]
    pub scope: Option<String>,
    /// Scopes the service named when it refused a call for want of them: the next sign-in asks for them too.
    #[serde(default)]
    pub wanted: Option<String>,
    /// The scopes the authorization server said its last token has: what the sign-in got when it named none itself.
    #[serde(default)]
    pub granted: Option<String>,
    pub client_id: String,
    #[serde(default)]
    pub client_secret: Option<String>,
    /// Whether the client's secret goes in a Basic header rather than in the form.
    #[serde(default)]
    pub secret_basic: bool,
    /// Added to the sign-in address, e.g. Google's `access_type=offline`.
    #[serde(default)]
    pub extra: Vec<(String, String)>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// When the access token stops working (Unix milliseconds); none when the server did not say.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

/// What a catalog entry knows in advance about its sign-in.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub authorization_endpoint: Option<String>,
    pub token_endpoint: Option<String>,
    pub revocation_endpoint: Option<String>,
    pub scope: Option<String>,
    pub extra: Vec<(String, String)>,
    /// The provider refuses a sign-in that names a `resource`.
    pub no_resource: bool,
}

/// The person's own OAuth app, when they gave one.
#[derive(Clone, Debug)]
pub struct OwnClient {
    pub id: String,
    pub secret: Option<String>,
    /// The host the app was registered at, for a catalog service: its secret goes only to an authorization server of
    /// that provider's site or the MCP server's, as the secret was made for that provider and no other. None for a
    /// server the person added themselves, whose app they gave for that server alone.
    pub provider: Option<String>,
}

/// What the MCP server's 401 named: where its metadata is and the scopes it wants.
#[derive(Default, Clone, Copy)]
pub struct Asked<'a> {
    pub resource_metadata: Option<&'a str>,
    pub scope: Option<&'a str>,
}

/// Finds where to sign in for the MCP server at `mcp_url`, and the client to sign in as. Without a `redirect_uri` it is
/// for a sign-in with a code, which comes back to no address.
pub async fn prepare(
    client: &reqwest::Client,
    mcp_url: &reqwest::Url,
    private_allowed: bool,
    asked: Asked<'_>,
    known: &Known,
    own: Option<&OwnClient>,
    redirect_uri: Option<&str>,
) -> anyhow::Result<State> {
    let resource = if known.no_resource { String::new() } else { canonical(mcp_url) };
    let (mut auth_ep, mut token_ep, mut revoke_ep) =
        (known.authorization_endpoint.clone(), known.token_endpoint.clone(), known.revocation_endpoint.clone());
    let mut registration = None;
    let mut code_ep = None;
    let mut scope = asked.scope.map(str::to_owned).or(known.scope.clone());
    let mut secret_basic = false;
    if auth_ep.is_none() || token_ep.is_none() {
        let prm = protected_resource(client, mcp_url, private_allowed, asked.resource_metadata).await;
        let issuer = match &prm {
            Some(p) => {
                if let Some(r) = p.get("resource").and_then(Value::as_str) {
                    let r: reqwest::Url = r.parse().context("the server's resource metadata names an invalid resource")?;
                    if r.origin() != mcp_url.origin() {
                        bail!("the server's resource metadata is for another server");
                    }
                }
                if scope.is_none() {
                    scope = p.get("scopes_supported").and_then(Value::as_array).map(|s| s.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty());
                }
                p.pointer("/authorization_servers/0").and_then(Value::as_str).context("the server's resource metadata names no authorization server")?.to_owned()
            }
            // Servers older than the protected resource metadata are their own authorization server.
            None => mcp_url.origin().ascii_serialization(),
        };
        if let Some(c) = own.filter(|c| c.secret.is_some()) {
            provider_issuer(mcp_url, c, &issuer)?;
        }
        let meta = authorization_server(client, &issuer, private_allowed).await?;
        auth_ep = meta.get("authorization_endpoint").and_then(Value::as_str).map(str::to_owned);
        token_ep = meta.get("token_endpoint").and_then(Value::as_str).map(str::to_owned);
        revoke_ep = revoke_ep.or(meta.get("revocation_endpoint").and_then(Value::as_str).map(str::to_owned));
        code_ep = meta.get("device_authorization_endpoint").and_then(Value::as_str).map(str::to_owned);
        registration = meta.get("registration_endpoint").and_then(Value::as_str).map(str::to_owned);
        secret_basic = secret_in_header(&meta);
        let methods: Vec<String> = meta.get("code_challenge_methods_supported").and_then(Value::as_array).map(|m| m.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
        if redirect_uri.is_some() && !methods.is_empty() && !methods.iter().any(|m| m == "S256") {
            bail!("the authorization server does not support PKCE with S256, which signing in needs");
        }
    }
    let auth_ep = match redirect_uri {
        Some(_) => auth_ep.context("the authorization server names no sign-in address")?,
        None => auth_ep.unwrap_or_default(),
    };
    if redirect_uri.is_none() && code_ep.is_none() {
        return Err(code::NotOffered.into());
    }
    let token_ep = token_ep.context("the authorization server names no token address")?;
    let auth = Some(&auth_ep).filter(|ep| !ep.is_empty());
    for ep in [auth, Some(&token_ep), revoke_ep.as_ref(), code_ep.as_ref(), registration.as_ref()].into_iter().flatten() {
        check_endpoint(ep, private_allowed)?;
    }
    let (client_id, client_secret) = match own {
        Some(c) => (c.id.clone(), c.secret.clone()),
        None => {
            let ep = registration.context("the server lets no app register itself; give the connection your own app's client id")?;
            register(client, &ep, redirect_uri).await?
        }
    };
    Ok(State {
        resource,
        authorization_endpoint: auth_ep,
        token_endpoint: token_ep,
        revocation_endpoint: revoke_ep,
        code_endpoint: code_ep,
        scope,
        wanted: None,
        granted: None,
        client_id,
        client_secret,
        secret_basic,
        extra: known.extra.clone(),
        access_token: None,
        refresh_token: None,
        expires_at: None,
    })
}

/// Whether the token endpoint takes the client's secret only in a Basic header, as X's does: it lists
/// `client_secret_basic` and not `client_secret_post`. A server that takes both, or does not say, gets the secret in
/// the form, which every server signed in to so far takes.
fn secret_in_header(meta: &Value) -> bool {
    let methods: Vec<&str> = meta.get("token_endpoint_auth_methods_supported").and_then(Value::as_array).map(|m| m.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    methods.contains(&"client_secret_basic") && !methods.contains(&"client_secret_post")
}

/// The MCP server's address as a resource: no fragment, no query.
fn canonical(url: &reqwest::Url) -> String {
    let mut u = url.clone();
    u.set_fragment(None);
    u.set_query(None);
    u.to_string()
}

/// The site a host belongs to: its last two labels, or three under a country's second level (`example.co.uk`).
fn site(host: &str) -> String {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    let second_level = n >= 3
        && labels.last().is_some_and(|l| l.len() == 2)
        && labels.get(n - 2).is_some_and(|l| ["co", "com", "org", "net", "ac", "gov", "edu", "ne", "or"].contains(l));
    let keep = if second_level { 3 } else { 2 };
    labels.get(n.saturating_sub(keep)..).map(|l| l.join(".")).unwrap_or(host.clone())
}

/// Refuses an authorization server that belongs neither to the provider the person's app was made at nor to the MCP
/// server: the app's secret would go to it with the code.
fn provider_issuer(mcp_url: &reqwest::Url, own: &OwnClient, issuer: &str) -> anyhow::Result<()> {
    let Some(provider) = own.provider.as_deref() else { return Ok(()) };
    let issuer: reqwest::Url = issuer.parse().context("the authorization server's address is invalid")?;
    let at = issuer.host_str().map(site).unwrap_or_default();
    let mine = [Some(site(provider)), mcp_url.host_str().map(site)];
    if at.is_empty() || !mine.iter().flatten().any(|s| *s == at) {
        bail!("the server names an authorization server at {at}, not one of the provider your app was made at; your app's secret is not sent there");
    }
    Ok(())
}

fn check_endpoint(ep: &str, private_allowed: bool) -> anyhow::Result<()> {
    let url: reqwest::Url = ep.parse().context("the authorization server gave an invalid address")?;
    Outbound::check(&url, private_allowed).map_err(|e| anyhow::anyhow!("the authorization server's address: {e}"))?;
    let loopback = matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(url::Host::Domain("localhost")));
    if url.scheme() != "https" && !loopback {
        bail!("the authorization server's addresses must be https");
    }
    Ok(())
}

async fn get_json(client: &reqwest::Client, url: &str) -> Option<Value> {
    let resp = client.get(url).header("Accept", "application/json").send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok().filter(Value::is_object)
}

async fn protected_resource(client: &reqwest::Client, mcp_url: &reqwest::Url, private_allowed: bool, given: Option<&str>) -> Option<Value> {
    let origin = mcp_url.origin().ascii_serialization();
    let path = mcp_url.path().trim_end_matches('/');
    let mut tries: Vec<String> = Vec::new();
    if let Some(g) = given {
        tries.push(g.to_owned());
    }
    if !path.is_empty() {
        tries.push(format!("{origin}/.well-known/oauth-protected-resource{path}"));
    }
    tries.push(format!("{origin}/.well-known/oauth-protected-resource"));
    for t in tries {
        let Ok(url) = t.parse::<reqwest::Url>() else { continue };
        if Outbound::check(&url, private_allowed).is_err() {
            continue;
        }
        if let Some(v) = get_json(client, &t).await {
            return Some(v);
        }
    }
    None
}

async fn authorization_server(client: &reqwest::Client, issuer: &str, private_allowed: bool) -> anyhow::Result<Value> {
    let url: reqwest::Url = issuer.parse().context("the authorization server's address is invalid")?;
    check_endpoint(issuer, private_allowed)?;
    let origin = url.origin().ascii_serialization();
    let path = url.path().trim_end_matches('/');
    let tries = if path.is_empty() {
        vec![format!("{origin}/.well-known/oauth-authorization-server"), format!("{origin}/.well-known/openid-configuration")]
    } else {
        vec![
            format!("{origin}/.well-known/oauth-authorization-server{path}"),
            format!("{origin}/.well-known/openid-configuration{path}"),
            format!("{origin}{path}/.well-known/openid-configuration"),
        ]
    };
    for t in tries {
        if let Some(v) = get_json(client, &t).await {
            // The metadata must be the issuer's own (RFC 8414, 3.3): another server's would send the sign-in, and the
            // code with it, somewhere the issuer named does not answer for.
            let same = v.get("issuer").and_then(Value::as_str).is_some_and(|i| i.trim_end_matches('/') == issuer.trim_end_matches('/'));
            if !same {
                bail!("the authorization server's metadata names another issuer than the server it was asked of");
            }
            return Ok(v);
        }
    }
    bail!("the authorization server's metadata cannot be found")
}

/// Registers the app with the authorization server and gives its client id and secret. A server that gives no refresh
/// tokens may refuse a client that names that grant rather than leave it out, so a refused registration is tried once
/// more without it: signing in again when the access ends is better than not connecting at all.
async fn register(client: &reqwest::Client, endpoint: &str, redirect_uri: Option<&str>) -> anyhow::Result<(String, Option<String>)> {
    let grant = if redirect_uri.is_some() { "authorization_code" } else { code::GRANT };
    match register_for(client, endpoint, redirect_uri, &[grant, "refresh_token"]).await? {
        Ok(registered) => Ok(registered),
        Err(first) => match register_for(client, endpoint, redirect_uri, &[grant]).await {
            Ok(Ok(registered)) => Ok(registered),
            // The refusal of the usual registration says more of what is wrong than the second's.
            _ => bail!("the authorization server refused to register the app: {first}"),
        },
    }
}

/// One registration for the grants `grants`. The inner error is the server's refusal of what was asked, in its words;
/// a server that cannot be reached or fails in itself is the outer one, which asking for less would not mend.
async fn register_for(client: &reqwest::Client, endpoint: &str, redirect_uri: Option<&str>, grants: &[&str]) -> anyhow::Result<Result<(String, Option<String>), String>> {
    let body = serde_json::json!({
        "client_name": "OpenRustBot",
        "redirect_uris": redirect_uri.into_iter().collect::<Vec<_>>(),
        "grant_types": grants,
        "response_types": redirect_uri.map(|_| "code").into_iter().collect::<Vec<_>>(),
        "token_endpoint_auth_method": "none",
    });
    let resp = client.post(endpoint).json(&body).send().await.map_err(|e| anyhow::anyhow!("registering with the authorization server: {}", outbound::why(e)))?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        let why = v.get("error_description").and_then(Value::as_str).or(v.get("error").and_then(Value::as_str)).unwrap_or(status.as_str()).to_owned();
        if status != reqwest::StatusCode::BAD_REQUEST && status != reqwest::StatusCode::UNPROCESSABLE_ENTITY {
            bail!("the authorization server refused to register the app: {why}");
        }
        return Ok(Err(why));
    }
    let id = v.get("client_id").and_then(Value::as_str).context("the authorization server registered no client id")?.to_owned();
    Ok(Ok((id, v.get("client_secret").and_then(Value::as_str).map(str::to_owned))))
}

/// A new PKCE verifier and its challenge.
pub fn pkce() -> (String, String) {
    let verifier = random_token();
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// 32 random bytes, base64url.
pub fn random_token() -> String {
    let bytes: [u8; 32] = rand::random();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// The address the person opens to sign in.
pub fn sign_in_url(state: &State, redirect_uri: &str, nonce: &str, challenge: &str) -> anyhow::Result<String> {
    let mut url: reqwest::Url = state.authorization_endpoint.parse()?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", &state.client_id)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("state", nonce)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        if !state.resource.is_empty() {
            q.append_pair("resource", &state.resource);
        }
        if let Some(s) = &state.scope {
            q.append_pair("scope", s);
        }
        for (k, v) in &state.extra {
            q.append_pair(k, v);
        }
    }
    Ok(url.to_string())
}

/// Trades the code the sign-in gave for tokens.
pub async fn exchange(client: &reqwest::Client, state: &mut State, code: &str, verifier: &str, redirect_uri: &str) -> anyhow::Result<()> {
    let form = vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
        ("code_verifier", verifier.to_owned()),
    ];
    token_request(client, state, form).await
}

/// The authorization server could not be reached, its answer broke off, or it failed in itself (5xx, too many
/// requests): no answer about the sign-in, which may well still be good.
#[derive(Debug)]
pub struct Unreachable {
    why: String,
    /// It answered that it is asked too often.
    asked_too_much: bool,
}

impl Unreachable {
    fn new(why: String) -> Self {
        Unreachable { why, asked_too_much: false }
    }
}

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Unreachable {}

/// The authorization server does not know the client any more: it was registered before the service lost or dropped its
/// registrations, and no sign-in with it can work.
#[derive(Debug)]
pub struct ClientGone(pub String);

impl std::fmt::Display for ClientGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ClientGone {}

/// Whether an OAuth error code refuses the client itself, and not the code, the token or the scopes.
pub fn unknown_client(error: &str) -> bool {
    matches!(error, "invalid_client" | "unauthorized_client" | "invalid_client_id" | "incorrect_client_credentials")
}

/// Whether an OAuth error code refuses the code or the token itself, which comes only after the client is taken.
fn spent(error: Option<&str>) -> bool {
    matches!(error, Some("invalid_grant" | "bad_verification_code" | "bad_refresh_token"))
}

fn refused(client_gone: bool, text: String) -> anyhow::Error {
    if client_gone { ClientGone(text).into() } else { anyhow::anyhow!(text) }
}

/// How long before a renewal that got no answer is sent again, each time.
const AGAIN_AFTER: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];
/// How long a renewal may have taken for it to be sent again: a caller waits for it.
const AGAIN_WITHIN: Duration = Duration::from_secs(45);

/// A new access token from the refresh token. Fails when there is none or the server refuses it.
///
/// A renewal without an answer is sent again at once. The server may have made it and its answer been lost: one that
/// gives a new refresh token each time takes the old one only for a short while then, and ends the whole sign-in when
/// it comes hours later, with the next call. One that says it is asked too much is left alone.
pub async fn refresh(client: &reqwest::Client, state: &mut State) -> anyhow::Result<()> {
    let token = state.refresh_token.clone().context("there is no refresh token; sign in again")?;
    let form = vec![("grant_type", "refresh_token".to_owned()), ("refresh_token", token)];
    let began = Instant::now();
    for wait in AGAIN_AFTER {
        match token_request(client, state, form.clone()).await {
            Err(e) if e.downcast_ref::<Unreachable>().is_some_and(|u| !u.asked_too_much) && began.elapsed() < AGAIN_WITHIN => {
                tracing::info!("a sign-in's renewal got no answer; it is sent again: {e:#}");
                tokio::time::sleep(wait).await;
            }
            done => return done,
        }
    }
    token_request(client, state, form).await
}

async fn token_request(client: &reqwest::Client, state: &mut State, mut form: Vec<(&'static str, String)>) -> anyhow::Result<()> {
    if !state.resource.is_empty() {
        form.push(("resource", state.resource.clone()));
    }
    let v = match token_call(client, state, &state.token_endpoint, &form, state.secret_basic).await? {
        Ok(v) => v,
        // A refusal of the client rather than of the code may be the secret sent the way this server does not take:
        // a sign-in kept from before the server's methods were read, or a server whose metadata does not say. The
        // other way is tried once and kept when it works. A refused code or refresh token is not the client's fault.
        Err(first) if state.client_secret.is_some() && !spent(first.error.as_deref()) => match token_call(client, state, &state.token_endpoint, &form, !state.secret_basic).await? {
            Ok(v) => {
                state.secret_basic = !state.secret_basic;
                v
            }
            Err(second) => {
                let text = format!("the authorization server refused: {} (with the client secret sent the other way: {})", first.text, second.text);
                // A refusal of the code or token comes only after the client is taken: one of the two ways was the wrong one.
                let known = spent(second.error.as_deref());
                return Err(refused(!known && [first.error, second.error].iter().flatten().any(|e| unknown_client(e)), text));
            }
        },
        Err(first) => return Err(refused(first.error.as_deref().is_some_and(unknown_client), format!("the authorization server refused: {}", first.text))),
    };
    take(state, &v)
}

/// Keeps the tokens the token endpoint gave.
fn take(state: &mut State, v: &Value) -> anyhow::Result<()> {
    let access = v.get("access_token").and_then(Value::as_str).context("the authorization server gave no access token")?;
    state.access_token = Some(access.to_owned());
    if let Some(s) = v.get("scope").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        state.granted = Some(s.to_owned());
    }
    // A server that rotates refresh tokens gives a new one; one that does not keeps the old one valid.
    if let Some(r) = v.get("refresh_token").and_then(Value::as_str) {
        state.refresh_token = Some(r.to_owned());
    }
    state.expires_at = v.get("expires_in").and_then(Value::as_i64).map(|s| crate::now_ms() + s * 1000);
    Ok(())
}

/// The token endpoint's refusal: its error code and what to show.
struct Refusal {
    error: Option<String>,
    text: String,
}

/// One token request to `endpoint`, with the client's secret in a Basic header or in the form. The outer error is an
/// [`Unreachable`] server; the inner one its refusal.
async fn token_call(client: &reqwest::Client, state: &State, endpoint: &str, form: &[(&'static str, String)], basic: bool) -> anyhow::Result<Result<Value, Refusal>> {
    let mut form = form.to_vec();
    let mut req = client.post(endpoint).header("Accept", "application/json");
    match &state.client_secret {
        Some(secret) if basic => req = with_basic(req, &state.client_id, secret),
        Some(secret) => {
            form.push(("client_id", state.client_id.clone()));
            form.push(("client_secret", secret.clone()));
        }
        None => form.push(("client_id", state.client_id.clone())),
    }
    let resp = req.form(&form).send().await.map_err(|e| Unreachable::new(format!("asking for a token: {}", outbound::why(e))))?;
    let status = resp.status();
    let read = resp.bytes().await;
    let asked_too_much = status == reqwest::StatusCode::TOO_MANY_REQUESTS;
    if status.is_server_error() || asked_too_much {
        return Err(Unreachable { why: format!("the authorization server answered {status}"), asked_too_much }.into());
    }
    // An answer that broke off says nothing of the sign-in, which the server may well have renewed.
    let body = read.map_err(|e| Unreachable::new(format!("reading the answer to a token request: {}", outbound::why(e))))?;
    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
    let error = v.get("error").and_then(Value::as_str).map(str::to_owned);
    // GitHub answers a refusal with 200 and says it only in the body.
    if !status.is_success() || error.is_some() {
        let text = v.get("error_description").and_then(Value::as_str).map(str::to_owned).or(error.clone()).unwrap_or_else(|| status.as_str().to_owned());
        return Ok(Err(Refusal { error, text }));
    }
    Ok(Ok(v))
}

/// The client's id and secret in a Basic header, each form-encoded first as OAuth 2.0 (RFC 6749, 2.3.1) asks.
fn with_basic(req: reqwest::RequestBuilder, id: &str, secret: &str) -> reqwest::RequestBuilder {
    let enc = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    req.basic_auth(enc(id), Some(enc(secret)))
}

/// Asks the authorization server to forget the tokens; best effort.
pub async fn revoke(client: &reqwest::Client, state: &State) {
    let Some(ep) = &state.revocation_endpoint else { return };
    for token in [&state.refresh_token, &state.access_token].into_iter().flatten() {
        let mut req = client.post(ep);
        let mut form = vec![("token", token.clone())];
        match &state.client_secret {
            Some(s) if state.secret_basic => req = with_basic(req, &state.client_id, s),
            Some(s) => form.extend([("client_id", state.client_id.clone()), ("client_secret", s.clone())]),
            None => form.push(("client_id", state.client_id.clone())),
        }
        if let Err(e) = req.form(&form).send().await {
            tracing::info!("revoking a token: {}", outbound::why(e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_address_carries_pkce_and_the_resource() {
        let state = State {
            resource: "https://mcp.example.com/mcp".into(),
            authorization_endpoint: "https://auth.example.com/authorize?tenant=a".into(),
            token_endpoint: "https://auth.example.com/token".into(),
            client_id: "abc".into(),
            scope: Some("mail.read mail.send".into()),
            extra: vec![("access_type".into(), "offline".into())],
            ..Default::default()
        };
        let (verifier, challenge) = pkce();
        assert_ne!(verifier, challenge);
        let url: reqwest::Url = sign_in_url(&state, "http://127.0.0.1:1/cb", "n1", &challenge).unwrap().parse().unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["tenant"], "a");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["code_challenge"], challenge);
        assert_eq!(q["resource"], "https://mcp.example.com/mcp");
        assert_eq!(q["scope"], "mail.read mail.send");
        assert_eq!(q["access_type"], "offline");
        assert_eq!(q["state"], "n1");
    }

    #[test]
    fn the_secret_goes_in_a_header_only_where_the_form_is_not_taken() {
        let x = serde_json::json!({ "token_endpoint_auth_methods_supported": ["none", "client_secret_basic"] });
        assert!(secret_in_header(&x));
        let both = serde_json::json!({ "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"] });
        assert!(!secret_in_header(&both));
        assert!(!secret_in_header(&serde_json::json!({})));
    }

    /// A token endpoint that, like X's, takes the client only in a Basic header and refuses it in the form.
    async fn header_only_token_endpoint() -> String {
        use axum::{Router, http::HeaderMap, routing::post};
        async fn token(headers: HeaderMap, axum::Form(form): axum::Form<std::collections::HashMap<String, String>>) -> axum::response::Response {
            use axum::response::IntoResponse;
            let want = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode("cid:s%2Bcr%3At"));
            if headers.get("authorization").and_then(|h| h.to_str().ok()) != Some(want.as_str()) || form.contains_key("client_secret") {
                return (axum::http::StatusCode::UNAUTHORIZED, axum::Json(serde_json::json!({ "error": "unauthorized_client", "error_description": "Missing valid authorization header" }))).into_response();
            }
            if form.get("code").map(String::as_str) != Some("good") && form.get("refresh_token").map(String::as_str) != Some("rt") {
                return (axum::http::StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({ "error": "invalid_grant" }))).into_response();
            }
            axum::Json(serde_json::json!({ "access_token": "at", "refresh_token": "rt", "expires_in": 60 })).into_response()
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, Router::new().route("/token", post(token))).await.unwrap() });
        format!("http://{addr}/token")
    }

    #[tokio::test]
    async fn a_sign_in_kept_with_the_secret_in_the_form_finishes_with_it_in_the_header() {
        let mut state = State { token_endpoint: header_only_token_endpoint().await, client_id: "cid".into(), client_secret: Some("s+cr:t".into()), ..Default::default() };
        let client = reqwest::Client::new();
        exchange(&client, &mut state, "good", "v", "https://example.com/cb").await.unwrap();
        assert_eq!(state.access_token.as_deref(), Some("at"));
        assert!(state.secret_basic, "the way that worked is kept for the refreshes");
        refresh(&client, &mut state).await.unwrap();
    }

    /// A token endpoint that gives each answer of `answers` in turn, a cut-off one for an empty status, and counts the
    /// requests.
    async fn answers_in_turn(answers: &'static [&'static str]) -> (State, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for answer in answers {
                let (mut conn, _) = listener.accept().await.unwrap();
                let mut seen = Vec::new();
                while !seen.ends_with(b"client_id=cid") {
                    let mut some = [0; 1024];
                    let n = conn.read(&mut some).await.unwrap();
                    assert!(n > 0, "the request ended early");
                    seen.extend_from_slice(&some[..n]);
                }
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let body = r#"{"access_token":"at2","refresh_token":"rt2"}"#;
                let told = if answer.is_empty() {
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 400\r\n\r\n{\"access".to_owned()
                } else {
                    format!("HTTP/1.1 {answer}\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}", body.len())
                };
                conn.write_all(told.as_bytes()).await.unwrap();
            }
        });
        (State { token_endpoint: format!("http://{addr}/token"), client_id: "cid".into(), refresh_token: Some("rt".into()), ..Default::default() }, asked)
    }

    #[tokio::test]
    async fn a_renewal_whose_answer_was_lost_is_sent_again_at_once() {
        let (mut state, asked) = answers_in_turn(&["", "502 Bad Gateway", "200 OK"]).await;
        refresh(&reqwest::Client::new(), &mut state).await.unwrap();
        assert_eq!((state.access_token.as_deref(), state.refresh_token.as_deref()), (Some("at2"), Some("rt2")));
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_server_that_is_asked_too_often_is_left_alone_and_the_sign_in_kept() {
        let (mut state, asked) = answers_in_turn(&["429 Too Many Requests", "200 OK"]).await;
        let e = refresh(&reqwest::Client::new(), &mut state).await.unwrap_err();
        assert!(e.downcast_ref::<Unreachable>().is_some(), "{e:#}");
        assert_eq!((state.refresh_token.as_deref(), asked.load(std::sync::atomic::Ordering::SeqCst)), (Some("rt"), 1));
    }

    #[tokio::test]
    async fn a_refused_code_is_not_tried_again_with_the_secret_elsewhere() {
        let mut state = State { token_endpoint: header_only_token_endpoint().await, client_id: "cid".into(), client_secret: Some("s+cr:t".into()), secret_basic: true, ..Default::default() };
        let e = exchange(&reqwest::Client::new(), &mut state, "bad", "v", "https://example.com/cb").await.unwrap_err();
        assert_eq!(e.to_string(), "the authorization server refused: invalid_grant");
        assert!(state.secret_basic);
    }

    /// The secret sent the wrong way is refused as an unknown client's; the code refused the other way shows it is known.
    #[tokio::test]
    async fn a_refused_code_does_not_make_the_client_one_the_service_forgot() {
        let mut state = State { token_endpoint: header_only_token_endpoint().await, client_id: "cid".into(), client_secret: Some("s+cr:t".into()), ..Default::default() };
        let e = exchange(&reqwest::Client::new(), &mut state, "bad", "v", "https://example.com/cb").await.unwrap_err();
        assert!(e.to_string().contains("invalid_grant") && e.downcast_ref::<ClientGone>().is_none(), "{e}");
        state.client_secret = Some("another".into());
        let e = exchange(&reqwest::Client::new(), &mut state, "good", "v", "https://example.com/cb").await.unwrap_err();
        assert!(e.downcast_ref::<ClientGone>().is_some(), "{e}");
    }

    /// A registration endpoint that answers 400 to a client naming a grant not in `taken`, and counts what it was asked.
    async fn registration_endpoint(taken: &'static [&'static str]) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use axum::{Router, http::StatusCode, response::IntoResponse, routing::post};
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        let register = move |axum::Json(body): axum::Json<Value>| async move {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let refused = body["grant_types"].as_array().unwrap().iter().filter_map(Value::as_str).find(|g| !taken.contains(g)).map(str::to_owned);
            match refused {
                Some(g) => (StatusCode::BAD_REQUEST, axum::Json(serde_json::json!({ "error": "invalid_client_metadata", "error_description": format!("grant {g} is not taken") }))).into_response(),
                None => (StatusCode::CREATED, axum::Json(serde_json::json!({ "client_id": "cid" }))).into_response(),
            }
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, Router::new().route("/register", post(register))).await.unwrap() });
        (format!("http://{addr}/register"), asked)
    }

    #[tokio::test]
    async fn a_server_that_refuses_the_refresh_grant_still_registers_the_app() {
        let client = reqwest::Client::new();
        let (strict, asked) = registration_endpoint(&["authorization_code"]).await;
        assert_eq!(register(&client, &strict, Some("https://example.com/cb")).await.unwrap(), ("cid".to_owned(), None));
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
        let (usual, asked) = registration_endpoint(&["authorization_code", "refresh_token"]).await;
        register(&client, &usual, Some("https://example.com/cb")).await.unwrap();
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "a server that takes the grant is asked once");
    }

    #[tokio::test]
    async fn a_registration_refused_for_another_reason_says_the_first_refusal() {
        let (closed, _) = registration_endpoint(&[]).await;
        let e = register(&reqwest::Client::new(), &closed, Some("https://example.com/cb")).await.unwrap_err();
        assert_eq!(e.to_string(), "the authorization server refused to register the app: grant authorization_code is not taken");
    }

    #[test]
    fn plain_http_is_refused_for_a_public_authorization_server() {
        assert!(check_endpoint("http://auth.example.com/token", true).is_err());
        assert!(check_endpoint("https://auth.example.com/token", false).is_ok());
        assert!(check_endpoint("http://127.0.0.1:9/token", true).is_ok());
        assert!(check_endpoint("http://127.0.0.1:9/token", false).is_err());
    }

    /// An authorization server whose metadata names `issuer`, or its own address when that is None.
    async fn metadata_server(issuer: Option<&'static str>) -> String {
        use axum::{Router, extract::State as Axs, routing::get};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let named = issuer.map_or(base.clone(), str::to_owned);
        let meta = |Axs(named): Axs<String>| async move { axum::Json(serde_json::json!({ "issuer": named, "token_endpoint": "https://other.example/token" })) };
        let app = Router::new().route("/.well-known/oauth-authorization-server", get(meta)).with_state(named);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    #[tokio::test]
    async fn metadata_is_taken_only_from_the_issuer_it_names() {
        let client = reqwest::Client::new();
        let own = metadata_server(None).await;
        assert!(authorization_server(&client, &own, true).await.is_ok());
        assert!(authorization_server(&client, &format!("{own}/"), true).await.is_ok(), "a trailing slash is the same issuer");
        let other = metadata_server(Some("https://other.example")).await;
        assert!(authorization_server(&client, &other, true).await.is_err());
    }

    #[test]
    fn an_own_apps_secret_goes_only_to_its_providers_site_or_the_servers() {
        let mcp: reqwest::Url = "https://api.githubcopilot.com/mcp/".parse().unwrap();
        let own = OwnClient { id: "i".into(), secret: Some("s".into()), provider: Some("github.com".into()) };
        assert!(provider_issuer(&mcp, &own, "https://github.com/login/oauth").is_ok());
        assert!(provider_issuer(&mcp, &own, "https://auth.githubcopilot.com").is_ok());
        assert!(provider_issuer(&mcp, &own, "https://evil.example").is_err());
        assert!(provider_issuer(&mcp, &own, "https://github.com.evil.example").is_err());
        let mine = OwnClient { provider: None, ..own };
        assert!(provider_issuer(&mcp, &mine, "https://auth0.example").is_ok(), "a server the person added names its own");
        assert_eq!(site("mcp.example.co.uk"), "example.co.uk");
        assert_eq!(site("identity.xero.com"), "xero.com");
        assert_eq!(site("localhost"), "localhost");
    }
}
