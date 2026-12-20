//! What the page said and asked for while the bot worked on it: the browser's own log (errors a script or the network
//! met, blocked content, deprecations) and the requests of its steps, kept for the bot to look at when a page does not
//! do what it should. They are noted only while a step runs, as the requests a step waits for are: the page's script
//! console is not listened to, because a browser that listens to it is one sites tell from a person's.

use crate::App;
use crate::browser::with_page;
use crate::mcp::{Caller, Tool};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

/// How many lines of each are kept: the newest.
const KEPT: usize = 100;
/// How many are given at once.
const GIVEN: usize = 50;
/// How many requests are remembered until they end.
const OPEN_MAX: usize = 500;
/// The longest a line is.
const LINE_MAX: usize = 400;

#[derive(Default)]
pub(crate) struct Log {
    /// The browser's log entries, as lines: level, source, text, where.
    console: VecDeque<(bool, String)>,
    /// The requests that ended, as lines, and whether each failed.
    network: VecDeque<(bool, String)>,
    /// The requests that began and have not ended: method, address and kind.
    open: HashMap<String, (String, String, String)>,
    /// The newest log entry seen, by its time: the browser sends those before again each time its log is listened
    /// to.
    newest: f64,
    /// The lines of the entries at that time, so one sent again is told from another of the same millisecond.
    at_newest: Vec<String>,
}

impl Log {
    pub(crate) fn note(&mut self, event: &Value) {
        let p = &event["params"];
        match event["method"].as_str().unwrap_or_default() {
            "Network.requestWillBeSent" => {
                if self.open.len() >= OPEN_MAX {
                    self.open.clear();
                }
                let id = p["requestId"].as_str().unwrap_or_default().to_owned();
                let r = &p["request"];
                let method = r["method"].as_str().unwrap_or("GET").to_owned();
                self.open.insert(id, (method, short_url(r["url"].as_str().unwrap_or_default()), p["type"].as_str().unwrap_or("Other").to_owned()));
            }
            "Network.responseReceived" => {
                let id = p["requestId"].as_str().unwrap_or_default();
                let r = &p["response"];
                let status = r["status"].as_i64().unwrap_or(0);
                let (method, url, kind) =
                    self.open.get(id).cloned().unwrap_or_else(|| ("GET".into(), short_url(r["url"].as_str().unwrap_or_default()), p["type"].as_str().unwrap_or("Other").into()));
                push(&mut self.network, status >= 400, format!("{method} {status} {kind} {url}"));
            }
            "Network.loadingFinished" => {
                self.open.remove(p["requestId"].as_str().unwrap_or_default());
            }
            "Network.loadingFailed" => {
                let Some((method, url, kind)) = self.open.remove(p["requestId"].as_str().unwrap_or_default()) else { return };
                // One the page dropped itself is not a failure of the site.
                if p["canceled"] == true {
                    return;
                }
                let why = p["blockedReason"].as_str().or(p["errorText"].as_str()).unwrap_or("failed");
                push(&mut self.network, true, format!("{method} {why} {kind} {url}"));
            }
            "Log.entryAdded" => {
                let e = &p["entry"];
                let at = e["timestamp"].as_f64().unwrap_or(0.0);
                let level = e["level"].as_str().unwrap_or("info");
                // The browser writes whole addresses in its words (a refused frame, a resource that did not load).
                let text = short_urls_in(e["text"].as_str().unwrap_or_default());
                let mut line = format!("{level} ({}): {text}", e["source"].as_str().unwrap_or("other"));
                if let Some(url) = e["url"].as_str().filter(|u| !u.is_empty()) {
                    line.push_str(&format!(" at {}", short_url(url)));
                    if let Some(n) = e["lineNumber"].as_i64() {
                        line.push_str(&format!(":{}", n + 1));
                    }
                }
                if at > 0.0 {
                    // Older than the newest is one sent again; at the same time, only the same line is.
                    if at < self.newest || (at <= self.newest && self.at_newest.contains(&line)) {
                        return;
                    }
                    if at > self.newest {
                        self.newest = at;
                        self.at_newest.clear();
                    }
                    self.at_newest.push(line.clone());
                }
                push(&mut self.console, level == "error", line);
            }
            _ => {}
        }
    }
}

fn push(to: &mut VecDeque<(bool, String)>, bad: bool, line: String) {
    if to.len() >= KEPT {
        to.pop_front();
    }
    to.push_back((bad, redact(&line).chars().take(LINE_MAX).collect()));
}

/// An address without what follows `?` or `#`, which often carries a sign-in or a person's own words, nor the name and
/// password it may carry before its host.
pub(crate) fn short_url(url: &str) -> String {
    let cut = match url.find(['?', '#']) {
        Some(at) => format!("{}?…", url.get(..at).unwrap_or_default()),
        None => url.to_owned(),
    };
    let cut = match cut.find("://").map(|at| at + 3) {
        Some(host) => {
            let after = cut.get(host..).unwrap_or_default();
            let authority = after.find('/').map_or(after, |end| after.get(..end).unwrap_or_default());
            match authority.rfind('@') {
                Some(at) => format!("{}{}", cut.get(..host).unwrap_or_default(), after.get(at + 1..).unwrap_or_default()),
                None => cut,
            }
        }
        None => cut,
    };
    cut.chars().take(300).collect()
}

/// `text` with each address in it cut as [`short_url`] cuts one.
fn short_urls_in(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let before = rest.get(..at).unwrap_or_default();
        let start = before.rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))).map_or(0, |i| i + 1);
        let after = rest.get(at..).unwrap_or_default();
        let end = at + after.find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '<' | '>' | '`' | '(' | ')')).unwrap_or(after.len());
        out.push_str(rest.get(..start).unwrap_or_default());
        out.push_str(&short_url(rest.get(start..end).unwrap_or_default()));
        rest = rest.get(end..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// Whether a word names a key or a password, whatever marks of JSON or quotes are about it.
fn names_secret(word: &str) -> bool {
    let name = word.to_lowercase();
    let name = name.trim_matches(|c: char| !c.is_alphanumeric());
    !name.is_empty() && ["token", "key", "secret", "password", "passwd", "auth", "session", "signature", "sig"].iter().any(|s| name.ends_with(s))
}

/// A line with what looks like a key or a password taken out: a page's log may print its own, as `token=abc`,
/// `"token":"abc"`, `"token": "abc"` or `password = abc`, or after `Bearer`.
fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut hide_next = false;
    // The word before named a secret alone, so a lone `=` or `:` after it comes before its value.
    let mut named = false;
    for (i, word) in line.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if word.is_empty() {
            continue;
        }
        if hide_next {
            out.push_str("[hidden]");
            hide_next = false;
            named = false;
            continue;
        }
        let lower = word.to_lowercase();
        if lower == "bearer" || lower == "basic" || (named && (word == "=" || word == ":")) {
            out.push_str(word);
            hide_next = true;
            named = false;
            continue;
        }
        named = false;
        match word.split_once(['=', ':']) {
            Some((name, value)) if names_secret(name) => {
                out.push_str(word.get(..=name.len()).unwrap_or(name));
                if value.is_empty() {
                    hide_next = true;
                } else {
                    out.push_str("[hidden]");
                }
            }
            Some(_) => out.push_str(word),
            None => {
                named = names_secret(word);
                out.push_str(word);
            }
        }
    }
    out
}

/// The lines asked for, newest last, each with what the bot must not read put out of sight before it is matched, so
/// a search cannot tell, a guess at a time, what is hidden in a line.
fn picked(lines: &VecDeque<(bool, String)>, hidden: &[String], bad_only: bool, contains: Option<&str>) -> Vec<String> {
    let picked: Vec<String> = lines
        .iter()
        .filter(|(bad, _)| !bad_only || *bad)
        .map(|(_, line)| crate::browser_tools::mask(line.clone(), hidden))
        .filter(|line| contains.is_none_or(|c| line.to_lowercase().contains(c)))
        .collect();
    picked.get(picked.len().saturating_sub(GIVEN)..).unwrap_or_default().to_vec()
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "browser_console",
            description: "What the browser said about the pages of your steps: script errors it reports, requests that \
                          failed, content it blocked, features a page used that are going away. Look here when a page \
                          does not do what it should. Only what happened while your steps ran is here, newest last; \
                          what a page's script printed to its own console is not.",
            input_schema: json!({
                "type": "object",
                "properties": { "errors_only": { "type": "boolean", "description": "Only the errors." } }
            }),
        },
        Tool {
            name: "browser_network",
            description: "The requests the pages made while your steps ran, newest last: method, status (or why it \
                          failed), kind and address, without what follows ? in it. Look here to see whether a form \
                          was sent, what a page fetched, or what failed.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "failed_only": { "type": "boolean", "description": "Only those that failed or were answered with an error." },
                    "contains": { "type": "string", "description": "Only those whose line has these words, such as a part of the address." }
                }
            }),
        },
    ]
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "browser_console" | "browser_network")
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let bad_only = args["errors_only"].as_bool().or(args["failed_only"].as_bool()).unwrap_or(false);
    let contains = args["contains"].as_str().map(str::to_lowercase).filter(|c| !c.trim().is_empty());
    let console = name == "browser_console";
    // What the vault typed lately and the person's card numbers, as every browser tool's answer hides them.
    let hidden = crate::browser_tools::hidden_for(app, caller).await;
    with_page(app, &caller.bot, async |s| {
        let lines = if console { &s.log.console } else { &s.log.network };
        let shown = picked(lines, &hidden, bad_only, contains.as_deref());
        Ok(match (shown.is_empty(), console) {
            (true, true) => "The browser said nothing about the pages of your steps.".to_owned(),
            (true, false) => "No such requests were made while your steps ran.".to_owned(),
            (false, _) => shown.join("\n"),
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(method: &str, params: Value) -> Value {
        json!({ "method": method, "params": params })
    }

    #[test]
    fn requests_and_log_lines_are_kept_short_and_without_secrets() {
        let mut log = Log::default();
        log.note(&ev("Network.requestWillBeSent", json!({ "requestId": "1", "type": "Fetch", "request": { "method": "POST", "url": "https://a.test/api/save?token=abc" } })));
        log.note(&ev("Network.responseReceived", json!({ "requestId": "1", "type": "Fetch", "response": { "status": 500, "url": "https://a.test/api/save?token=abc" } })));
        log.note(&ev("Network.requestWillBeSent", json!({ "requestId": "2", "type": "Image", "request": { "method": "GET", "url": "https://a.test/x.png" } })));
        log.note(&ev("Network.loadingFailed", json!({ "requestId": "2", "errorText": "net::ERR_NAME_NOT_RESOLVED" })));
        log.note(&ev("Network.requestWillBeSent", json!({ "requestId": "3", "type": "Fetch", "request": { "method": "GET", "url": "https://a.test/poll" } })));
        log.note(&ev("Network.loadingFailed", json!({ "requestId": "3", "errorText": "net::ERR_ABORTED", "canceled": true })));
        let net: Vec<&str> = log.network.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(net, ["POST 500 Fetch https://a.test/api/save?…", "GET net::ERR_NAME_NOT_RESOLVED Image https://a.test/x.png"]);
        assert!(log.network.iter().all(|(bad, _)| *bad));

        let entry = |at: f64, text: &str| ev("Log.entryAdded", json!({ "entry": { "level": "error", "source": "javascript", "text": text, "timestamp": at, "url": "https://a.test/app.js", "lineNumber": 9 } }));
        log.note(&entry(1.0, "refresh failed: Authorization: Bearer sk-123 api_key=zzz"));
        // Listened to again, the browser sends the same entry once more.
        log.note(&entry(1.0, "refresh failed: Authorization: Bearer sk-123 api_key=zzz"));
        assert_eq!(log.console.len(), 1);
        assert_eq!(log.console[0].1, "error (javascript): refresh failed: Authorization: Bearer [hidden] api_key=[hidden] at https://a.test/app.js:10");
        // Another entry of the same millisecond is kept.
        log.note(&entry(1.0, "second failure"));
        log.note(&entry(1.0, "second failure"));
        assert_eq!(log.console.len(), 2);
        // An address in the browser's words loses what follows ? and a name and password before its host.
        log.note(&entry(2.0, "Refused to frame 'https://app.test/cb?code=AUTH&access_token=xyz' because of https://ada:hunter2@intra.test/x."));
        let said = &log.console[2].1;
        assert!(said.contains("'https://app.test/cb?…'") && said.contains("https://intra.test/x."), "{said}");
        assert!(!said.contains("AUTH") && !said.contains("xyz") && !said.contains("hunter2"), "{said}");
    }

    #[test]
    fn a_secret_is_hidden_however_it_is_written() {
        for line in ["{\"token\": \"abc\"}", "{\"token\":\"abc\"}", "password = abc", "password: abc", "api_key=abc", "Authorization: Bearer abc"] {
            let said = redact(line);
            assert!(!said.contains("abc") && said.contains("[hidden]"), "{line} gave {said}");
        }
        assert_eq!(redact("GET /a  b = c"), "GET /a  b = c");
        assert_eq!(short_url("https://ada:pw@x.test/p?q=1"), "https://x.test/p?…");
        assert_eq!(short_url("https://x.test/a@b"), "https://x.test/a@b");
    }

    #[test]
    fn a_search_matches_lines_only_as_the_bot_would_read_them() {
        let lines: VecDeque<(bool, String)> = [(true, "GET 401 Document https://intra.test/hunter2/".to_owned()), (false, "GET 200 Image https://a.test/x.png".to_owned())].into();
        let hidden = vec!["hunter2".to_owned()];
        assert!(picked(&lines, &hidden, false, Some("hunt")).is_empty(), "a guess at what is hidden finds nothing");
        assert_eq!(picked(&lines, &hidden, true, Some("intra")), vec![format!("GET 401 Document https://intra.test/{}/", "••••••")]);
        assert_eq!(picked(&lines, &hidden, false, None).len(), 2);
    }
}
