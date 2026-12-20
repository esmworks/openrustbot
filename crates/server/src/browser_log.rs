//! What the page said and asked for while the bot worked on it: the browser's own log (errors a script or the network
//! met, blocked content, deprecations) and the requests of its steps, kept for the bot to look at when a page does not
//! do what it should. They are noted only while a step runs, as the requests a step waits for are: the page's script
//! console is not listened to, because a browser that listens to it is one sites tell from a person's.

use crate::App;
use crate::browser::with_page;
use crate::mcp::Tool;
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
                if at != 0.0 && at <= self.newest {
                    return;
                }
                self.newest = self.newest.max(at);
                let level = e["level"].as_str().unwrap_or("info");
                let mut line = format!("{level} ({}): {}", e["source"].as_str().unwrap_or("other"), e["text"].as_str().unwrap_or_default());
                if let Some(url) = e["url"].as_str().filter(|u| !u.is_empty()) {
                    line.push_str(&format!(" at {}", short_url(url)));
                    if let Some(n) = e["lineNumber"].as_i64() {
                        line.push_str(&format!(":{}", n + 1));
                    }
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

/// An address without what follows `?` or `#`, which often carries a sign-in or a person's own words.
pub(crate) fn short_url(url: &str) -> String {
    match url.find(['?', '#']) {
        Some(at) => format!("{}?…", url.get(..at).unwrap_or_default()),
        None => url.to_owned(),
    }
    .chars()
    .take(300)
    .collect()
}

/// A line with what looks like a key or a password taken out: a page's log may print its own.
fn redact(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut hide_next = false;
    for (i, word) in line.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if hide_next {
            out.push_str("[hidden]");
            hide_next = false;
            continue;
        }
        let lower = word.to_lowercase();
        hide_next = lower == "bearer" || lower == "basic";
        match word.split_once(['=', ':']) {
            Some((name, value))
                if !value.is_empty()
                    && ["token", "key", "secret", "password", "passwd", "auth", "session", "signature", "sig"].iter().any(|s| name.to_lowercase().trim_matches(['"', '\'']).ends_with(s)) =>
            {
                out.push_str(word.get(..=name.len()).unwrap_or(name));
                out.push_str("[hidden]");
            }
            _ => out.push_str(word),
        }
    }
    out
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

pub async fn call(app: &App, bot: &str, name: &str, args: &Value) -> anyhow::Result<String> {
    let bad_only = args["errors_only"].as_bool().or(args["failed_only"].as_bool()).unwrap_or(false);
    let contains = args["contains"].as_str().map(str::to_lowercase).filter(|c| !c.trim().is_empty());
    let console = name == "browser_console";
    with_page(app, bot, async |s| {
        let lines = if console { &s.log.console } else { &s.log.network };
        let hidden: Vec<&str> = s.hide.iter().map(|(v, _)| v.as_str()).filter(|v| !v.is_empty()).collect();
        let picked: Vec<String> = lines
            .iter()
            .filter(|(bad, line)| (!bad_only || *bad) && contains.as_deref().is_none_or(|c| line.to_lowercase().contains(c)))
            .map(|(_, line)| hidden.iter().fold(line.clone(), |l, h| l.replace(h, "[hidden]")))
            .collect();
        let shown = picked.get(picked.len().saturating_sub(GIVEN)..).unwrap_or_default();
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
    }
}
