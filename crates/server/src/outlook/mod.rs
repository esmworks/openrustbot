//! Outlook mail and calendar, of a work or a personal Microsoft account, run by this server with Microsoft Graph.
//!
//! No tool server stands behind this connection: every tool is one of this server's, so reading them asks Graph only
//! whether the sign-in works ([`works`]). What leaves the person's account asks them first, as mail from Gmail does:
//! a mail, and also an event with people invited, since Outlook mails every one of them when it is made, changed or
//! cancelled and has no way to be told not to ([`crate::mail_card`]).
//!
//! Ids are asked for as the ones that stay: Outlook's usual id of a mail changes when the mail is moved, and a bot
//! would be left holding one that names nothing.

mod awaited;
mod calendar;
mod files;
mod mail;
mod send;
mod time;
mod watch;

pub(crate) use awaited::wrote;
pub(crate) use watch::watch;

use crate::App;
use crate::connections::{Row, StoredTool};
use crate::mcp::Caller;
use crate::outbound;
use anyhow::{Context, bail};
use reqwest::Method;
use serde_json::Value;
use std::sync::OnceLock;

pub const CATALOG: &str = "outlook";

/// Mail, sending and the calendar; who the person is; and `offline_access`, without which no refresh token is given
/// and the person would sign in again every hour.
const SCOPES: &str = "offline_access User.Read Mail.ReadWrite Mail.Send Calendars.ReadWrite";

/// The most one answer of Graph's may take here, a kept file included.
const ANSWER_MAX: usize = 40 * 1024 * 1024;

/// How the person signs in to a Microsoft account.
pub(crate) fn sign_in(app: &App) -> crate::oauth::Known {
    let m = app.connections.microsoft();
    crate::oauth::Known {
        authorization_endpoint: Some(m.authorize),
        token_endpoint: Some(m.token),
        scope: Some(SCOPES.into()),
        // Microsoft reads what the sign-in is for from its scopes, and refuses one that names a resource as well.
        no_resource: true,
        // A person with a work and a personal account picks which one this connection is.
        extra: vec![("prompt".into(), "select_account".into())],
        ..Default::default()
    }
}

/// Where the sign-in comes back to: a server only this computer reaches is `localhost` for Microsoft, whose page for
/// registering an app takes no address with the number in it, and which tells `localhost` apart by no port.
pub(crate) fn redirect(usual: String) -> String {
    match usual.strip_prefix("http://127.0.0.1") {
        Some(rest) if rest.starts_with([':', '/']) => format!("http://localhost{rest}"),
        _ => usual,
    }
}

pub fn tools() -> Vec<StoredTool> {
    let mut all = mail::tools();
    all.extend(files::tools());
    all.extend(send::tools());
    all.extend(calendar::tools());
    all
}

/// Whether the sign-in is taken, asked with the smallest question there is.
pub(crate) async fn works(app: &App, row: &Row, token: &str) -> Result<(), crate::mcp_client::Failure> {
    use crate::mcp_client::Failure;
    let api = app.connections.microsoft().api;
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner));
    let resp = client
        .get(format!("{api}?$select=id"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| Failure::Other(format!("Outlook cannot be reached: {}", outbound::why(e))))?;
    match resp.status() {
        s if s.is_success() => Ok(()),
        reqwest::StatusCode::UNAUTHORIZED => Err(Failure::Unauthorized { resource_metadata: None, scope: None, insufficient_scope: false }),
        s => {
            let v: Value = resp.json().await.unwrap_or_default();
            Err(Failure::Other(format!("Outlook refused: {}", refusal(s, &v))))
        }
    }
}

/// Runs one of [`tools`].
pub async fn call(app: &App, caller: &Caller, row: &Row, token: &str, name: &str, args: &Value) -> anyhow::Result<String> {
    let api = app.connections.microsoft().api;
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, &row.owner));
    let graph = Graph { client, api: &api, token, signed: Some((app, row)), renewed: OnceLock::new() };
    let zone = time::Zone::of(app, &caller.person).await;
    if mail::NAMES.contains(&name) {
        let said = mail::call(&graph, &zone, name, args).await?;
        if mail::CHANGES.contains(&name) {
            crate::turn_proof::changed(app, &caller.chat, &row.name, name).await;
        }
        return Ok(said);
    }
    if files::NAMES.contains(&name) {
        return files::call(app, caller, &graph, name, args).await;
    }
    if send::NAMES.contains(&name) {
        return send::call(app, caller, row, &graph, name, args).await;
    }
    if calendar::NAMES.contains(&name) {
        return calendar::call(app, caller, row, &graph, &zone, name, args).await;
    }
    bail!("no tool {name}")
}

/// Where a tool reaches the person's account, and with what.
struct Graph<'a> {
    client: &'a reqwest::Client,
    api: &'a str,
    token: &'a str,
    /// Whose sign-in it is, to renew it when it runs out during the call, as it can while a card waits.
    signed: Option<(&'a App, &'a Row)>,
    renewed: OnceLock<String>,
}

/// Bodies as plain text rather than the HTML they are kept as.
const AS_TEXT: &str = r#"outlook.body-content-type="text""#;

impl Graph<'_> {
    /// The address of `path` under the account, each part of it escaped, with `query`.
    fn url(&self, path: &[&str], query: &[(&str, &str)]) -> anyhow::Result<reqwest::Url> {
        let mut url: reqwest::Url = self.api.parse()?;
        url.path_segments_mut().map_err(|()| anyhow::anyhow!("not an address of an API"))?.extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        Ok(url)
    }

    async fn get(&self, path: &[&str], query: &[(&str, &str)], prefer: Option<&str>) -> anyhow::Result<Value> {
        self.ask(Method::GET, self.url(path, query)?, prefer, None).await
    }

    async fn post(&self, path: &[&str], body: Option<Value>) -> anyhow::Result<Value> {
        self.ask(Method::POST, self.url(path, &[])?, None, body).await
    }

    async fn patch(&self, path: &[&str], body: Value) -> anyhow::Result<Value> {
        self.ask(Method::PATCH, self.url(path, &[])?, None, Some(body)).await
    }

    async fn delete(&self, path: &[&str]) -> anyhow::Result<()> {
        self.ask(Method::DELETE, self.url(path, &[])?, None, None).await.map(|_| ())
    }

    /// The page a listing said comes next. The address goes through the bot and back, so it is held to this account's
    /// API: the sign-in goes with the request, and must not go anywhere else.
    async fn next(&self, link: &str, prefer: Option<&str>) -> anyhow::Result<Value> {
        let (url, api): (reqwest::Url, reqwest::Url) = (link.parse().context("next is what an earlier answer gave as next")?, self.api.parse()?);
        let under = url.path().strip_prefix(api.path().trim_end_matches('/')).is_some_and(|rest| rest.starts_with('/'));
        if url.origin() != api.origin() || !under || !url.username().is_empty() || url.password().is_some() {
            bail!("next is what an earlier answer gave as next");
        }
        self.ask(Method::GET, url, prefer, None).await
    }

    async fn ask(&self, method: Method, url: reqwest::Url, prefer: Option<&str>, body: Option<Value>) -> anyhow::Result<Value> {
        let bytes = self.bytes(method, url, prefer, body, ANSWER_MAX).await?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).context("Outlook gave an answer that cannot be read")
    }

    /// The bytes at `path`: a file, or a mail as it was sent.
    async fn raw(&self, path: &[&str], most: usize) -> anyhow::Result<Vec<u8>> {
        self.bytes(Method::GET, self.url(path, &[])?, None, None, most).await
    }

    async fn bytes(&self, method: Method, url: reqwest::Url, prefer: Option<&str>, body: Option<Value>, most: usize) -> anyhow::Result<Vec<u8>> {
        let token = self.renewed.get().map_or(self.token, String::as_str);
        let mut resp = self.request(&method, &url, prefer, body.as_ref(), token).await?;
        // Refused for its sign-in, the request did nothing, so it is safe to make again with a new one.
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            && self.renewed.get().is_none()
            && let Some((app, row)) = self.signed
        {
            let fresh = crate::connections::refresh_token(app, row).await?;
            let fresh = fresh.context("The sign-in ended. The person signs in to Outlook again in Settings › Connections.")?;
            resp = self.request(&method, &url, prefer, body.as_ref(), self.renewed.get_or_init(|| fresh)).await?;
        }
        let status = resp.status();
        let mut out = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|e| anyhow::anyhow!("Outlook's answer broke off: {}", outbound::why(e)))? {
            if out.len() + chunk.len() > most {
                bail!("The answer is larger than {} MB.", most >> 20);
            }
            out.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            bail!("Outlook refused: {}", refusal(status, &serde_json::from_slice(&out).unwrap_or_default()));
        }
        Ok(out)
    }

    async fn request(&self, method: &Method, url: &reqwest::Url, prefer: Option<&str>, body: Option<&Value>, token: &str) -> anyhow::Result<reqwest::Response> {
        let stays = r#"IdType="ImmutableId""#;
        let mut req = self.client.request(method.clone(), url.clone()).bearer_auth(token);
        req = req.header("Prefer", prefer.map_or_else(|| stays.to_owned(), |p| format!("{stays}, {p}")));
        req = match body {
            Some(b) => req.json(b),
            // Sending a draft is a request with nothing in it, and Graph wants that said.
            None if *method == Method::POST => req.header("Content-Length", "0"),
            None => req,
        };
        req.send().await.map_err(|e| anyhow::anyhow!("Outlook cannot be reached: {}", outbound::why(e)))
    }
}

/// Why Graph refused, in words that say what helps.
fn refusal(status: reqwest::StatusCode, v: &Value) -> String {
    let said = v.pointer("/error/message").and_then(Value::as_str).filter(|m| !m.is_empty()).unwrap_or(status.as_str());
    match status {
        reqwest::StatusCode::FORBIDDEN => {
            format!("{said} (If the permission is missing, the person signs in to Outlook again in Settings › Connections; an organisation may also need to allow the app.)")
        }
        reqwest::StatusCode::TOO_MANY_REQUESTS => format!("{said} (Too many requests; try again in a minute.)"),
        _ => said.to_owned(),
    }
}

/// A text argument, trimmed; none when it is left out or empty.
fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// An id as Outlook gives it, checked before it goes into an address.
fn checked<'a>(id: &'a str, key: &str) -> anyhow::Result<&'a str> {
    if id.is_empty() || id.len() > 1000 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=+/".contains(&b)) {
        bail!("{key} is an id as Outlook gives it");
    }
    Ok(id)
}

fn id<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    checked(text(args, key).with_context(|| format!("{key} is needed"))?, key)
}

/// The ids of a list, at most `most` of them.
fn ids<'a>(args: &'a Value, key: &str, most: usize) -> anyhow::Result<Vec<&'a str>> {
    let list = args.get(key).and_then(Value::as_array).filter(|a| !a.is_empty()).with_context(|| format!("{key} is needed"))?;
    if list.len() > most {
        bail!("at most {most} ids in one call");
    }
    list.iter().map(|v| checked(v.as_str().unwrap_or_default().trim(), key)).collect()
}

/// The rows of a listing.
fn rows(v: &Value) -> &[Value] {
    v.get("value").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
}

/// Someone as `Name <address>`, or the address alone.
fn person(v: &Value) -> Option<String> {
    let of = |k: &str| v.pointer(&format!("/emailAddress/{k}")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let address = of("address")?;
    Some(match of("name") {
        Some(name) if !name.eq_ignore_ascii_case(address) => format!("{name} <{address}>"),
        _ => address.to_owned(),
    })
}

fn people(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(person).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_tool_says_whether_it_only_reads_and_has_a_name_of_its_own() {
        let mut seen = std::collections::HashSet::new();
        for t in tools() {
            assert!(t.here && seen.insert(t.name.clone()), "{}", t.name);
            assert!(t.annotations.as_ref().and_then(|a| a.get("readOnlyHint")).and_then(Value::as_bool).is_some(), "{}", t.name);
        }
    }

    #[tokio::test]
    async fn the_sign_in_goes_to_no_other_address_than_the_accounts() {
        let client = reqwest::Client::new();
        let graph = Graph { client: &client, api: "https://graph.example.com/v1.0/me", token: "t", signed: None, renewed: OnceLock::new() };
        for link in [
            "https://other.example.com/v1.0/me/messages",
            "http://graph.example.com/v1.0/me/messages",
            "https://graph.example.com/v1.0/users/x/messages",
            "https://graph.example.com/v1.0/men/messages",
            "https://graph.example.com/v1.0/me/../users",
            "https://a@graph.example.com/v1.0/me/messages",
            "messages",
        ] {
            let said = graph.next(link, None).await.unwrap_err().to_string();
            assert!(said.contains("an earlier answer"), "{link}: {said}");
        }
    }

    #[test]
    fn a_server_on_this_computer_is_signed_in_to_as_localhost() {
        assert_eq!(redirect("http://127.0.0.1:7420/api/x".into()), "http://localhost:7420/api/x");
        for kept in ["https://bots.example.com/api/x", "http://127.0.0.1.example.com/api/x"] {
            assert_eq!(redirect(kept.into()), kept);
        }
    }

    #[test]
    fn an_id_cannot_lead_out_of_the_account() {
        assert!(id(&json!({ "messageId": "AAkALg-_AA==" }), "messageId").is_ok());
        for bad in ["..", "a?b", "a#b", "a b", ""] {
            assert!(id(&json!({ "messageId": bad }), "messageId").is_err(), "{bad}");
        }
        let client = reqwest::Client::new();
        let graph = Graph { client: &client, api: "https://graph.example.com/v1.0/me", token: "t", signed: None, renewed: OnceLock::new() };
        assert_eq!(graph.url(&["messages", "a/b="], &[]).unwrap().path(), "/v1.0/me/messages/a%2Fb=");
    }
}
