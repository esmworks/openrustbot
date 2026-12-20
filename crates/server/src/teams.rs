//! Microsoft Teams through an Azure bot. Teams reaches a bot only by Azure Bot Service calling a public HTTPS address,
//! so there is nothing to listen on: each message arrives at `POST /api/teams/{bot}/messages`, which no access key
//! guards. The Bot Framework's signed token does: it must be signed by a key the Bot Framework publishes, name this
//! Azure bot as its audience, and speak for the connector address the message says it came from. Only then is the
//! message read, and only to that address are answers sent.
//!
//! Answers go out with a token the server asks Microsoft for with the Azure bot's App ID and client secret. The secret
//! is sealed at rest and never logged or kept in an error.

use crate::App;
use crate::chatapp::{Account, CallError, Heard, Kind, Link, Place, handle, load, plain, set_error};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::ConnectChatApp;
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::signature::Verifier;
use rsa::{BigUint, RsaPublicKey};
use serde_json::{Value, json};
use sha2::Sha256;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Where the Bot Framework publishes the keys its tokens are signed with.
const OPENID: &str = "https://login.botframework.com/v1/.well-known/openidconfiguration";
const ISSUER: &str = "https://api.botframework.com";
const SCOPE: &str = "https://api.botframework.com/.default";
/// How far a token's clock may differ from this server's.
const SKEW_SECS: i64 = 300;
/// A key the Bot Framework has not published yet is looked for again no sooner than this.
const KEYS_EVERY: Duration = Duration::from_secs(5 * 60);
/// A token is asked for again this long before it runs out.
const TOKEN_EARLY: Duration = Duration::from_secs(5 * 60);

/// A key the Bot Framework signs with, and the channels it speaks for when it names them.
#[derive(Clone)]
struct Key {
    public: RsaPublicKey,
    endorsements: Option<Vec<String>>,
}

/// The Bot Framework's keys and the tokens the server asked Microsoft for.
#[derive(Default)]
pub(crate) struct Teams {
    keys: tokio::sync::Mutex<Keys>,
    tokens: Mutex<HashMap<String, (String, Instant)>>,
    openid: RwLock<Option<String>>,
}

#[derive(Default)]
struct Keys {
    by_kid: HashMap<String, Key>,
    /// When the keys were last asked for, whether or not that worked.
    tried: Option<Instant>,
}

impl Teams {
    /// Drops the token kept for `bot`, when its credentials change or go.
    pub(crate) fn forget_token(&self, bot: &str) {
        self.tokens.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(bot);
    }

    fn openid(&self) -> String {
        self.openid.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone().or_else(|| std::env::var("OPENRUSTBOT_TEAMS_OPENID").ok()).unwrap_or_else(|| OPENID.to_owned())
    }
}

impl crate::chatapp::ChatApps {
    /// Another address for the Bot Framework's OpenID metadata, for tests.
    pub fn set_teams_openid(&self, url: &str) {
        *self.teams.openid.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(url.to_owned());
    }
}

/// The address the Azure bot's messaging endpoint is set to: whole when the server knows where it is reached from
/// outside, else the path alone.
pub(crate) fn endpoint(app: &App, bot: &str) -> String {
    let path = format!("/api/teams/{bot}/messages");
    match app.config.public_url.as_deref().map(|u| u.trim_end_matches('/')).filter(|u| !u.is_empty()) {
        Some(base) => format!("{base}{path}"),
        None => path,
    }
}

/// The App ID and tenant in what was given, or what is wrong with them.
pub(crate) fn ids(given: &ConnectChatApp) -> Result<(String, Option<String>), &'static str> {
    let id = given.app_id.as_deref().unwrap_or_default().trim().to_ascii_lowercase();
    let shape = [8, 4, 4, 4, 12];
    let parts: Vec<&str> = id.split('-').collect();
    if parts.len() != 5 || parts.iter().zip(shape).any(|(p, n)| p.len() != n || !p.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err("give the Azure bot's Microsoft App ID, which looks like 00000000-0000-0000-0000-000000000000");
    }
    let tenant = given.tenant.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if let Some(t) = tenant
        && (t.len() > 100 || !t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')))
    {
        return Err("the tenant is an id like 00000000-0000-0000-0000-000000000000 or a domain like contoso.onmicrosoft.com");
    }
    Ok((id, tenant.map(str::to_owned)))
}

/// What sending to Teams needs of a link, for tasks that outlive the borrow of it.
#[derive(Clone)]
pub(crate) struct Sender {
    bot: String,
    app_id: String,
    tenant: Option<String>,
    secret: String,
    service_url: Option<String>,
}

impl Sender {
    pub(crate) fn of(link: &Link) -> Sender {
        Sender { bot: link.bot.clone(), app_id: link.account_id.clone(), tenant: link.tenant.clone(), secret: link.token.clone(), service_url: link.service_url.clone() }
    }
}

/// A token for the Bot Framework's connector, from Microsoft, for this App ID and secret.
async fn fetch_token(app: &App, app_id: &str, tenant: Option<&str>, secret: &str) -> Result<(String, Duration), CallError> {
    let url = format!("{}/{}/oauth2/v2.0/token", app.chatapps.base(Kind::Teams), tenant.unwrap_or("botframework.com"));
    let response = app
        .http
        .post(url)
        .timeout(Duration::from_secs(20))
        .form(&[("grant_type", "client_credentials"), ("client_id", app_id), ("client_secret", secret), ("scope", SCOPE)])
        .send()
        .await
        .map_err(plain)?;
    let status = response.status().as_u16();
    let v: Value = response.json().await.unwrap_or(Value::Null);
    if (200..300).contains(&status) {
        let token = v.get("access_token").and_then(Value::as_str).ok_or_else(|| CallError::Other("Microsoft gave no token".into()))?;
        return Ok((token.to_owned(), Duration::from_secs(v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600))));
    }
    // Microsoft's description ends in trace and correlation ids; the first line says what is wrong.
    let why = v.get("error_description").and_then(Value::as_str).and_then(|d| d.lines().next()).or_else(|| v.get("error").and_then(Value::as_str)).map_or_else(|| format!("HTTP {status}"), str::to_owned);
    Err(match status {
        400 | 401 => CallError::Gone(why),
        429 => CallError::Wait(5),
        _ => CallError::Other(why),
    })
}

/// Checks the App ID, secret and tenant by asking for a token with them.
pub(crate) async fn probe(app: &App, app_id: &str, tenant: Option<&str>, secret: &str) -> Result<Account, CallError> {
    fetch_token(app, app_id, tenant, secret).await?;
    Ok(Account { id: app_id.to_owned(), name: app_id.to_owned() })
}

/// The token to send with, kept until shortly before it runs out; `fresh` asks again.
async fn token(app: &App, who: &Sender, fresh: bool) -> Result<String, CallError> {
    if !fresh && let Some((token, until)) = app.chatapps.teams.tokens.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&who.bot) && *until > Instant::now() {
        return Ok(token.clone());
    }
    let (token, lasts) = fetch_token(app, &who.app_id, who.tenant.as_deref(), &who.secret).await?;
    let until = Instant::now() + lasts.saturating_sub(TOKEN_EARLY).max(Duration::from_secs(60));
    app.chatapps.teams.tokens.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(who.bot.clone(), (token.clone(), until));
    Ok(token)
}

/// `{service}/v3/conversations/{conversation}/activities`, with the conversation id (which holds `:`, `@` or `;`)
/// kept to one path segment.
fn activities_url(service: &str, conversation: &str) -> Result<url::Url, CallError> {
    let mut url = url::Url::parse(service).map_err(|_| CallError::Other("Teams gave an address that is not one".into()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(CallError::Other("Teams gave an address that is not http or https".into()));
    }
    url.path_segments_mut().map_err(|_| CallError::Other("Teams gave an address that is not one".into()))?.pop_if_empty().extend(["v3", "conversations", conversation, "activities"]);
    Ok(url)
}

/// One activity to a conversation, at the connector the conversation's last message came from.
async fn send(app: &App, who: &Sender, conversation: &str, activity: &Value) -> Result<(), CallError> {
    let service = who.service_url.as_deref().ok_or_else(|| CallError::Other("Teams has not said yet where to answer; send the bot a message there".into()))?;
    let url = activities_url(service, conversation)?;
    for attempt in 0..2 {
        let token = token(app, who, attempt == 1).await?;
        let response = app.http.post(url.clone()).bearer_auth(token).timeout(Duration::from_secs(20)).json(activity).send().await.map_err(plain)?;
        let status = response.status().as_u16();
        match status {
            200..=299 => return Ok(()),
            // The token may have been revoked early: ask for a new one once.
            401 if attempt == 0 => continue,
            401 => return Err(CallError::Gone("the Teams connector did not accept the bot's token".into())),
            429 => {
                let after = response.headers().get(header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(5);
                return Err(CallError::Wait(after.clamp(1, 60)));
            }
            _ => return Err(CallError::Other(format!("HTTP {status}"))),
        }
    }
    Err(CallError::Other("the Teams connector did not accept the bot's token".into()))
}

pub(crate) async fn say(app: &App, link: &Link, conversation: &str, text: &str) -> Result<(), CallError> {
    send(app, &Sender::of(link), conversation, &json!({ "type": "message", "text": shown(text), "textFormat": "xml" })).await
}

/// A bot's Markdown as the HTML Teams shows (`textFormat: xml`): plain text showed its marks as they were. Teams'
/// own Markdown would also draw any HTML the answer holds, which may be a page's or a person's words; here only the
/// marks become tags, and everything else is escaped. Lines are kept as breaks, which HTML would join, except in a
/// code block, which keeps its own.
fn shown(markdown: &str) -> String {
    let html = crate::telegram_html::html(markdown);
    let mut out = String::with_capacity(html.len());
    let mut rest = html.as_str();
    while let Some(at) = rest.find("<pre>") {
        out.push_str(&rest[..at].replace('\n', "<br>"));
        let block = &rest[at..];
        let end = block.find("</pre>").map_or(block.len(), |e| e + "</pre>".len());
        out.push_str(&block[..end]);
        rest = &block[end..];
    }
    out.push_str(&rest.replace('\n', "<br>"));
    out
}

/// The "typing" sign, which fades in a few seconds.
pub(crate) async fn typing(app: &App, who: &Sender, conversation: &str) -> Result<(), CallError> {
    send(app, who, conversation, &json!({ "type": "typing" })).await
}

/// The keys the Bot Framework signs with, by their ids, as its OpenID metadata points to them.
async fn fetch_keys(app: &App) -> Result<HashMap<String, Key>, String> {
    let get = |url: String| async move {
        let r = app.http.get(url).timeout(Duration::from_secs(10)).send().await.map_err(|e| e.without_url().to_string())?;
        r.error_for_status().map_err(|e| e.without_url().to_string())?.json::<Value>().await.map_err(|e| e.without_url().to_string())
    };
    let meta = get(app.chatapps.teams.openid()).await?;
    let jwks = get(meta.get("jwks_uri").and_then(Value::as_str).ok_or("the Bot Framework's metadata names no keys")?.to_owned()).await?;
    let number = |v: &Value| v.as_str().and_then(|s| URL_SAFE_NO_PAD.decode(s).ok()).map(|b| BigUint::from_bytes_be(&b));
    let mut keys = HashMap::new();
    for k in jwks.get("keys").and_then(Value::as_array).into_iter().flatten() {
        let (Some(kid), Some(n), Some(e)) = (k.get("kid").and_then(Value::as_str), number(k.get("n").unwrap_or(&Value::Null)), number(k.get("e").unwrap_or(&Value::Null))) else { continue };
        if k.get("kty").and_then(Value::as_str) == Some("RSA")
            && let Ok(public) = RsaPublicKey::new(n, e)
        {
            let endorsements = k.get("endorsements").and_then(Value::as_array).map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect());
            keys.insert(kid.to_owned(), Key { public, endorsements });
        }
    }
    Ok(keys)
}

/// The key with this id: one kept, or after asking the Bot Framework again (no sooner than every few minutes, so a
/// caller making up ids cannot make the server ask for each).
async fn key_for(app: &App, kid: &str) -> Result<Option<Key>, String> {
    let mut keys = app.chatapps.teams.keys.lock().await;
    if let Some(key) = keys.by_kid.get(kid) {
        return Ok(Some(key.clone()));
    }
    if keys.tried.is_some_and(|t| t.elapsed() < KEYS_EVERY) {
        return Ok(None);
    }
    keys.tried = Some(Instant::now());
    keys.by_kid = fetch_keys(app).await?;
    Ok(keys.by_kid.get(kid).cloned())
}

/// What a token's claims must be: issued by the Bot Framework for this audience, current, and for the connector
/// address the activity names.
fn check_claims(claims: &Value, audience: &str, service_url: Option<&str>, now: i64) -> Result<(), &'static str> {
    if claims["iss"] != ISSUER {
        return Err("wrong issuer");
    }
    let for_us = match claims.get("aud").unwrap_or(&Value::Null) {
        Value::String(a) => a == audience,
        Value::Array(list) => list.iter().any(|a| a == audience),
        _ => false,
    };
    if !for_us {
        return Err("wrong audience");
    }
    let exp = claims.get("exp").and_then(Value::as_i64).ok_or("no expiry")?;
    if exp + SKEW_SECS < now {
        return Err("expired");
    }
    if claims.get("nbf").and_then(Value::as_i64).is_some_and(|nbf| nbf - SKEW_SECS > now) {
        return Err("not valid yet");
    }
    // Answers go to the activity's address with the bot's own token, so the token must name that address: one that
    // names none could carry any.
    let claimed = claims.get("serviceurl").or_else(|| claims.get("serviceUrl")).and_then(Value::as_str).ok_or("no service address")?;
    if service_url.map(|u| u.trim_end_matches('/')) != Some(claimed.trim_end_matches('/')) {
        return Err("the token is for another service address");
    }
    Ok(())
}

/// Whether a key may sign for an activity of `channel`: a key that names the channels it speaks for signs only for
/// those, so a token from another channel of the same Azure bot is not taken for a Teams message.
fn endorses(endorsements: Option<&[String]>, channel: Option<&str>) -> bool {
    endorsements.is_none_or(|list| channel.is_some_and(|c| list.iter().any(|e| e == c)))
}

/// Checks a bearer token of the Bot Framework: RS256, by a published key that speaks for the activity's channel, with
/// claims as `check_claims` asks.
async fn verify(app: &App, jwt: &str, audience: &str, service_url: Option<&str>, channel: Option<&str>) -> Result<(), String> {
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).map_err(|_| "not a token".to_owned());
    let mut parts = jwt.split('.');
    let (Some(head), Some(body), Some(sig), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err("not a token".into()) };
    let header: Value = serde_json::from_slice(&decode(head)?).map_err(|_| "not a token".to_owned())?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err("not signed with RS256".into());
    }
    let kid = header.get("kid").and_then(Value::as_str).ok_or("no key id")?;
    let key = key_for(app, kid).await?.ok_or_else(|| "signed with a key the Bot Framework does not publish".to_owned())?;
    if !endorses(key.endorsements.as_deref(), channel) {
        return Err("signed with a key that does not speak for this channel".into());
    }
    let signature = Signature::try_from(decode(sig)?.as_slice()).map_err(|_| "not a signature".to_owned())?;
    VerifyingKey::<Sha256>::new(key.public).verify(format!("{head}.{body}").as_bytes(), &signature).map_err(|_| "the signature is wrong".to_owned())?;
    let claims: Value = serde_json::from_slice(&decode(body)?).map_err(|_| "not a token".to_owned())?;
    check_claims(&claims, audience, service_url, crate::now_ms() / 1000).map_err(str::to_owned)
}

/// `POST /api/teams/{bot}/messages`: Azure Bot Service delivers an activity. Answered at once; what is in it is read in
/// a task. Anything that is not signed for this bot is refused, and nothing happens.
pub(crate) async fn messages(State(app): State<Arc<App>>, Path(bot): Path<String>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let Some(jwt) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")) else { return StatusCode::UNAUTHORIZED };
    let Ok(activity) = serde_json::from_slice::<Value>(&body) else { return StatusCode::BAD_REQUEST };
    let link = match load(&app, &bot, Kind::Teams).await {
        Ok(Some(link)) => link,
        Ok(None) => return StatusCode::UNAUTHORIZED,
        Err(e) => {
            tracing::warn!(bot, "cannot read the Teams link: {e:#}");
            return StatusCode::INTERNAL_SERVER_ERROR;
        }
    };
    if let Err(why) = verify(&app, jwt.trim(), &link.account_id, activity.get("serviceUrl").and_then(Value::as_str), activity.get("channelId").and_then(Value::as_str)).await {
        tracing::debug!(bot, "refused a call to the Teams endpoint: {why}");
        return StatusCode::UNAUTHORIZED;
    }
    tokio::spawn(async move {
        // Signed for this bot, so working again.
        if link.error.is_some() {
            set_error(&app, &bot, Kind::Teams, None).await;
        }
        if let Err(e) = take(&app, &bot, &activity).await {
            tracing::warn!(bot, "cannot take a Teams message: {e:#}");
        }
    });
    StatusCode::OK
}

/// A person's words: in a one-to-one chat, or in a group chat or channel thread when they mention the bot (Teams
/// sends a bot only those, unless the app asks for more). Typing signs, edits and the bot's own are left.
async fn take(app: &Arc<App>, bot: &str, a: &Value) -> anyhow::Result<()> {
    if let Some(post) = channel_post(a) {
        offer_to_routines(app, bot, &post).await;
    }
    match heard(a) {
        Some(heard) => handle(app, bot, Kind::Teams, &heard).await,
        None => Ok(()),
    }
}

/// A message of a channel, from anyone but a bot, as a routine's Teams trigger reads it: whatever Teams sends the app
/// there, a mention of it or (with the manifest's permission) any message.
struct ChannelPost {
    channel: String,
    id: String,
    from: String,
    text: String,
}

fn channel_post(a: &Value) -> Option<ChannelPost> {
    if a.get("type").and_then(Value::as_str) != Some("message") || a.pointer("/from/role").and_then(Value::as_str) == Some("bot") {
        return None;
    }
    if a.pointer("/conversation/conversationType").and_then(Value::as_str) != Some("channel") {
        return None;
    }
    let channel = crate::routine_triggers::base_conversation(a.pointer("/conversation/id").and_then(Value::as_str)?);
    let mut text = a.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
    // A mention is markup around a name: the name stays, its tags go.
    for tag in ["<at>", "</at>"] {
        text = text.replace(tag, "");
    }
    Some(ChannelPost {
        channel: channel.to_owned(),
        id: a.get("id").and_then(Value::as_str)?.to_owned(),
        from: a.pointer("/from/name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        text: text.trim().to_owned(),
    })
}

/// Gives the message to the routines of the bot's paired person that watch its channel.
async fn offer_to_routines(app: &Arc<App>, bot: &str, post: &ChannelPost) {
    let Ok(Some(link)) = load(app, bot, Kind::Teams).await else { return };
    if link.paired_user.is_none() {
        return;
    }
    let routines = crate::routine_triggers::for_teams(app, &link.person, &post.channel).await;
    if routines.is_empty() {
        return;
    }
    let p = crate::routine_triggers::TeamsPost { channel: &post.channel, id: &post.id, from: &post.from, text: &post.text };
    crate::routine_triggers::teams_message(app, &routines, &p).await;
}

fn heard(a: &Value) -> Option<Heard> {
    if a.get("type").and_then(Value::as_str) != Some("message") || a.pointer("/from/role").and_then(Value::as_str) == Some("bot") {
        return None;
    }
    let personal = match a.pointer("/conversation/conversationType").and_then(Value::as_str) {
        Some("personal") => true,
        Some("groupChat" | "channel") => false,
        _ => return None,
    };
    let from = a.get("from").unwrap_or(&Value::Null);
    let user = [from.get("aadObjectId").unwrap_or(&Value::Null), &from["id"]].into_iter().find_map(|v| v.as_str().filter(|s| !s.is_empty()))?;
    let channel = a.pointer("/conversation/id").and_then(Value::as_str)?;
    let id = a.get("id").and_then(Value::as_str)?;
    let service = a.get("serviceUrl").and_then(Value::as_str)?;
    if !url::Url::parse(service).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
        return None;
    }
    let mut text = a.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
    let place = if personal {
        None
    } else {
        // Only a line that mentions the bot is for it; the mention itself is not part of what was said.
        let me = a.pointer("/recipient/id").and_then(Value::as_str)?;
        let mine = a.get("entities").and_then(Value::as_array)?.iter().filter(|e| e.get("type").and_then(Value::as_str) == Some("mention") && e.pointer("/mentioned/id").and_then(Value::as_str) == Some(me)).collect::<Vec<_>>();
        if mine.is_empty() {
            return None;
        }
        for m in mine {
            if let Some(said) = m.get("text").and_then(Value::as_str) {
                text = text.replace(said, "");
            }
        }
        let name = a.pointer("/channelData/channel/name").or_else(|| a.pointer("/conversation/name")).and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned);
        Some(Place { root: String::new(), called: true, to_someone_else: false, name })
    };
    Some(Heard {
        user: user.to_owned(),
        user_name: from.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned),
        channel: channel.to_owned(),
        id: id.to_owned(),
        text: text.trim().to_owned(),
        // A message with formatting comes with an HTML copy of its text; any other attachment is a file or a card.
        has_media: a.get("attachments").and_then(Value::as_array).is_some_and(|list| list.iter().any(|x| !x.get("contentType").and_then(Value::as_str).is_some_and(|t| t.starts_with("text/html")))),
        files: vec![],
        service_url: Some(service.to_owned()),
        place,
        quoted: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_shows_its_marks_and_no_html_of_its_own() {
        assert_eq!(shown("**Done** <img src=x onerror=alert(1)>\n- one\n```\na\nb\n```\nend"), "<b>Done</b> &lt;img src=x onerror=alert(1)&gt;<br>• one<br><pre>a\nb</pre><br>end");
    }

    fn claims() -> Value {
        json!({ "iss": ISSUER, "aud": "app-1", "exp": 2000, "nbf": 1000, "serviceurl": "https://smba.example/emea/" })
    }

    #[test]
    fn a_token_must_be_current_and_for_this_bot_and_address() {
        let ok = |c: &Value, now| check_claims(c, "app-1", Some("https://smba.example/emea"), now);
        assert_eq!(ok(&claims(), 1500), Ok(()));
        // The clock may be five minutes off either way.
        assert_eq!(ok(&claims(), 2000 + SKEW_SECS), Ok(()));
        assert_eq!(ok(&claims(), 2001 + SKEW_SECS), Err("expired"));
        assert_eq!(ok(&claims(), 1000 - SKEW_SECS), Ok(()));
        assert_eq!(ok(&claims(), 999 - SKEW_SECS), Err("not valid yet"));
        assert_eq!(check_claims(&claims(), "app-2", Some("https://smba.example/emea"), 1500), Err("wrong audience"));
        assert_eq!(check_claims(&json!({ "iss": "https://evil.example", "aud": "app-1", "exp": 2000 }), "app-1", None, 1500), Err("wrong issuer"));
        assert_eq!(check_claims(&claims(), "app-1", Some("https://other.example/"), 1500), Err("the token is for another service address"));
        assert_eq!(check_claims(&claims(), "app-1", None, 1500), Err("the token is for another service address"));
        let mut no_service = claims();
        no_service.as_object_mut().unwrap().remove("serviceurl");
        assert_eq!(check_claims(&no_service, "app-1", Some("https://other.example"), 1500), Err("no service address"));
        let mut many = claims();
        many["aud"] = json!(["x", "app-1"]);
        assert_eq!(ok(&many, 1500), Ok(()));
    }

    #[test]
    fn a_key_that_names_its_channels_signs_only_for_them() {
        let teams = vec!["msteams".to_owned(), "skype".to_owned()];
        assert!(endorses(Some(&teams), Some("msteams")));
        assert!(!endorses(Some(&teams), Some("webchat")));
        assert!(!endorses(Some(&teams), None));
        assert!(!endorses(Some(&[]), Some("msteams")));
        // A key that names none is not held to any.
        assert!(endorses(None, Some("webchat")));
    }

    #[test]
    fn the_app_id_and_tenant_are_checked() {
        let given = |id: &str, tenant: Option<&str>| ConnectChatApp { app_id: Some(id.into()), tenant: tenant.map(str::to_owned), ..Default::default() };
        let id = "0A1B2C3D-0000-4000-8000-0123456789AB";
        assert_eq!(ids(&given(&format!(" {id} "), Some(""))).unwrap(), (id.to_ascii_lowercase(), None));
        assert_eq!(ids(&given(id, Some("contoso.onmicrosoft.com"))).unwrap().1.as_deref(), Some("contoso.onmicrosoft.com"));
        assert!(ids(&given("not-a-guid", None)).is_err());
        assert!(ids(&ConnectChatApp::default()).is_err());
        assert!(ids(&given(id, Some("a/../b"))).is_err());
    }

    #[test]
    fn a_group_line_is_read_only_when_it_mentions_the_bot() {
        let line = |entities: Value| json!({ "type": "message", "id": "m1", "serviceUrl": "https://smba.example/", "text": "<at>Leaf</at> sum it up",
            "from": { "id": "29:u", "aadObjectId": "aad-1", "name": "Ada" }, "recipient": { "id": "28:app" },
            "conversation": { "id": "19:c@thread.tacv2;messageid=5", "conversationType": "channel" },
            "channelData": { "channel": { "name": "General" } }, "entities": entities });
        let h = heard(&line(json!([{ "type": "mention", "text": "<at>Leaf</at>", "mentioned": { "id": "28:app" } }]))).unwrap();
        assert_eq!((h.text.as_str(), h.place.unwrap().name.as_deref()), ("sum it up", Some("General")));
        assert!(heard(&line(json!([{ "type": "mention", "text": "<at>Bo</at>", "mentioned": { "id": "29:bo" } }]))).is_none());
        assert!(heard(&line(json!([]))).is_none());
    }

    #[test]
    fn a_conversation_id_stays_one_path_segment() {
        let url = activities_url("https://smba.example/emea/", "a:1b/c;messageid=2").unwrap();
        assert_eq!(url.path(), "/emea/v3/conversations/a:1b%2Fc;messageid=2/activities");
        assert!(activities_url("ftp://x", "a").is_err());
    }
}
