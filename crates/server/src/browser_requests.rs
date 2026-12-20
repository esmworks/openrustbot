//! What a browser step waits for before the page is read. A fixed wait was too long for a step that loads nothing and
//! too short for a page that fetches its data after it is shown; waiting for the load event held a step for every
//! picture. A step instead waits while the requests it started that change what the page shows are open, and reads
//! the page once none has been for a moment.

use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long the page must have no open request of the step's before it is read.
pub const QUIET: Duration = Duration::from_millis(100);
/// The longest a step waits on its requests: some pages fetch for as long as they are open.
pub const BUSY: Duration = Duration::from_secs(1);
/// How long a click or typing is given at least: a page may answer it only after a short timer, as a search field
/// that fetches suggestions once typing pauses, with nothing sent before then.
pub const REACT: Duration = Duration::from_millis(400);

/// Requests whose answer changes what the page shows: the page's document, its scripts and the data they fetch, and
/// the document of a frame inside it. Pictures, fonts, styles and media go on loading without holding a step, and so
/// do live feeds (event streams, sockets), which never end. What a frame inside does after its document is shown is
/// left out: ad frames go on loading and asking for as long as the page is open.
fn page_work(kind: &str, top_frame: bool) -> bool {
    match kind {
        "Document" => true,
        "Script" | "XHR" | "Fetch" => top_frame,
        _ => false,
    }
}

/// The requests of one step, from the DevTools `Network` and `Page` events seen while it runs.
#[derive(Debug)]
pub struct StepRequests {
    /// The top frame, whose loading is the page moving to another address.
    top: String,
    /// Open requests by id; true for the top frame's own document.
    open: HashMap<String, bool>,
    /// When a request last started or ended.
    changed: Instant,
    /// The top frame started loading another document.
    moving: bool,
    /// That document is shown (its DOMContentLoaded, or its loading stopped).
    shown: bool,
    /// What each request of the step's is (its method and address), to name the ones that fail.
    asked: HashMap<String, String>,
    /// The top frame's document came in this step: its address, and whether it asks for the browser's own sign-in
    /// (HTTP Basic or Digest), which `browser_login` answers from the vault.
    pub top_answer: Option<(String, bool)>,
    /// The step's requests that failed or were answered with an error: a form that did not send, data that did not
    /// come, which the page may show only as nothing happening.
    pub failed: Vec<String>,
}

/// How many failed requests a step tells of.
const FAILED_MAX: usize = 5;

/// What the step is waiting on, if anything.
#[derive(Debug, PartialEq, Eq)]
pub enum Wait {
    /// Nothing more: the page can be read.
    Done,
    /// Requests of the step are open, or it has been only a moment since the last one.
    Requests,
    /// The page is moving to another address and its new document is not shown yet.
    Moving,
}

impl StepRequests {
    pub fn new(top: String, now: Instant) -> StepRequests {
        StepRequests { top, open: HashMap::new(), changed: now, moving: false, shown: false, asked: HashMap::new(), failed: vec![], top_answer: None }
    }

    pub fn note(&mut self, event: &Value, now: Instant) {
        let p = &event["params"];
        let top = |p: &Value| p["frameId"].as_str() == Some(self.top.as_str());
        match event["method"].as_str() {
            Some("Network.requestWillBeSent") if page_work(p["type"].as_str().unwrap_or(""), top(p)) => {
                let Some(id) = p["requestId"].as_str() else { return };
                let document = p["type"] == "Document" && top(p);
                self.open.insert(id.to_owned(), document);
                self.changed = now;
                // Without its query, which often carries a sign-in, as the request log names it.
                let url: String = crate::browser_log::short_url(p.pointer("/request/url").and_then(Value::as_str).unwrap_or_default()).chars().take(200).collect();
                self.asked.insert(id.to_owned(), format!("{} {url}", p.pointer("/request/method").and_then(Value::as_str).unwrap_or("GET")));
            }
            Some("Network.responseReceived") => {
                let status = p.pointer("/response/status").and_then(Value::as_u64).unwrap_or(0);
                if p["requestId"].as_str().and_then(|id| self.open.get(id)) == Some(&true) {
                    let url = p.pointer("/response/url").and_then(Value::as_str).unwrap_or_default().to_owned();
                    let asks = status == 401
                        && p.pointer("/response/headers").and_then(Value::as_object).is_some_and(|h| {
                            h.iter().any(|(k, v)| k.eq_ignore_ascii_case("www-authenticate") && v.as_str().is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("basic") || v.trim_start().to_ascii_lowercase().starts_with("digest")))
                        });
                    self.top_answer = Some((url, asks));
                }
                if status >= 400
                    && let Some(asked) = p["requestId"].as_str().and_then(|id| self.asked.get(id))
                {
                    // A site that signs in with the browser's own box (HTTP Basic or Digest) shows nothing to type into.
                    let headers = p.pointer("/response/headers").and_then(Value::as_object);
                    let asks_sign_in = status == 401
                        && headers.is_some_and(|h| h.iter().any(|(k, v)| k.eq_ignore_ascii_case("www-authenticate") && v.as_str().is_some_and(|v| !v.trim().is_empty())));
                    let words = if asks_sign_in {
                        format!("{asked}: answered {status}; the site asks for a username and password in the browser's own sign-in box (HTTP sign-in); browser_login answers it from the person's vault")
                    } else {
                        format!("{asked}: answered {status}")
                    };
                    self.fail(words);
                }
            }
            Some("Network.loadingFailed") if p["canceled"] != true => {
                if let Some(asked) = p["requestId"].as_str().and_then(|id| self.asked.get(id)) {
                    let words = format!("{asked}: {}", p["errorText"].as_str().unwrap_or("failed"));
                    self.fail(words);
                }
                if p["requestId"].as_str().is_some_and(|id| self.open.remove(id).is_some()) {
                    self.changed = now;
                }
            }
            Some("Network.loadingFinished" | "Network.loadingFailed") => {
                if p["requestId"].as_str().is_some_and(|id| self.open.remove(id).is_some()) {
                    self.changed = now;
                }
            }
            Some("Page.frameStartedLoading") if top(p) => {
                self.moving = true;
                self.shown = false;
            }
            Some("Page.domContentEventFired" | "Page.loadEventFired") => self.shown = true,
            Some("Page.frameStoppedLoading") if top(p) => self.shown = true,
            _ => {}
        }
    }

    fn fail(&mut self, words: String) {
        if self.failed.len() < FAILED_MAX && !self.failed.contains(&words) {
            self.failed.push(words);
        }
    }

    /// What there is still to wait for at `now`, the step's settling having begun at `start` and to last at least
    /// `floor` while the page stays where it was: a page the step sent elsewhere has no timer of the old one to wait
    /// for.
    pub fn wait(&self, start: Instant, floor: Duration, now: Instant) -> Wait {
        if self.moving && !self.shown {
            return Wait::Moving;
        }
        let floor = if self.moving { Duration::ZERO } else { floor };
        if !self.open.is_empty() || now < self.changed.max(start) + QUIET || now < start + floor {
            return Wait::Requests;
        }
        Wait::Done
    }

    /// Whether the top frame's own document is still coming: it is given as long as a page load, not `BUSY`.
    pub fn document_open(&self) -> bool {
        self.open.values().any(|d| *d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(method: &str, params: Value) -> Value {
        json!({ "method": method, "params": params })
    }

    #[test]
    fn a_step_that_loads_nothing_is_done_after_a_moment() {
        let t0 = Instant::now();
        let r = StepRequests::new("top".into(), t0);
        assert_eq!(r.wait(t0, Duration::ZERO, t0), Wait::Requests);
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + QUIET), Wait::Done);
    }

    #[test]
    fn a_fetch_holds_the_step_until_it_ends_and_a_moment_after_but_a_picture_does_not() {
        let t0 = Instant::now();
        let mut r = StepRequests::new("top".into(), t0);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "1", "type": "Fetch", "frameId": "top" })), t0);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "2", "type": "Image", "frameId": "top" })), t0);
        let later = t0 + Duration::from_millis(700);
        assert_eq!(r.wait(t0, Duration::ZERO, later), Wait::Requests);
        r.note(&ev("Network.loadingFinished", json!({ "requestId": "1" })), later);
        assert_eq!(r.wait(t0, Duration::ZERO, later + Duration::from_millis(50)), Wait::Requests);
        assert_eq!(r.wait(t0, Duration::ZERO, later + QUIET), Wait::Done);
    }

    #[test]
    fn the_page_moving_elsewhere_holds_the_step_until_its_document_is_shown_and_a_frame_inside_does_not() {
        let t0 = Instant::now();
        let mut r = StepRequests::new("top".into(), t0);
        r.note(&ev("Page.frameStartedLoading", json!({ "frameId": "ad" })), t0);
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + QUIET), Wait::Done);
        r.note(&ev("Page.frameStartedLoading", json!({ "frameId": "top" })), t0);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "d", "type": "Document", "frameId": "top" })), t0);
        assert!(r.document_open());
        r.note(&ev("Network.loadingFinished", json!({ "requestId": "d" })), t0);
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + Duration::from_secs(1)), Wait::Moving);
        r.note(&ev("Page.domContentEventFired", json!({})), t0);
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + Duration::from_secs(1)), Wait::Done);
    }

    #[test]
    fn a_click_or_typing_is_given_its_floor_for_a_fetch_that_starts_late() {
        let t0 = Instant::now();
        let mut r = StepRequests::new("top".into(), t0);
        assert_eq!(r.wait(t0, REACT, t0 + QUIET), Wait::Requests);
        let late = t0 + Duration::from_millis(300);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "s", "type": "Fetch", "frameId": "top" })), late);
        assert_eq!(r.wait(t0, REACT, t0 + REACT), Wait::Requests);
        r.note(&ev("Network.loadingFinished", json!({ "requestId": "s" })), t0 + REACT);
        assert_eq!(r.wait(t0, REACT, t0 + REACT + QUIET), Wait::Done);

        // A click that sent the page elsewhere is done once the new page is shown.
        let mut r = StepRequests::new("top".into(), t0);
        r.note(&ev("Page.frameStartedLoading", json!({ "frameId": "top" })), t0);
        r.note(&ev("Page.domContentEventFired", json!({})), t0);
        assert_eq!(r.wait(t0, REACT, t0 + QUIET), Wait::Done);
    }

    #[test]
    fn a_frame_inside_holds_the_step_for_its_document_only() {
        let t0 = Instant::now();
        let mut r = StepRequests::new("top".into(), t0);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "a", "type": "Script", "frameId": "ad" })), t0);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "b", "type": "XHR", "frameId": "ad" })), t0);
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + QUIET), Wait::Done);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "f", "type": "Document", "frameId": "ad" })), t0);
        assert!(!r.document_open());
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + QUIET), Wait::Requests);
    }

    #[test]
    fn the_steps_requests_that_fail_are_named_and_a_picture_or_a_cancelled_one_is_not() {
        let t0 = Instant::now();
        let mut r = StepRequests::new("top".into(), t0);
        let asked = |id: &str, kind: &str, method: &str, url: &str| ev("Network.requestWillBeSent", json!({ "requestId": id, "type": kind, "frameId": "top", "request": { "method": method, "url": url } }));
        r.note(&asked("1", "Fetch", "POST", "https://x.test/api/save?token=secret"), t0);
        r.note(&ev("Network.responseReceived", json!({ "requestId": "1", "response": { "status": 500 } })), t0);
        r.note(&asked("2", "XHR", "GET", "https://x.test/api/list"), t0);
        r.note(&ev("Network.loadingFailed", json!({ "requestId": "2", "errorText": "net::ERR_CONNECTION_REFUSED", "canceled": false })), t0);
        r.note(&asked("3", "Image", "GET", "https://x.test/a.png"), t0);
        r.note(&ev("Network.responseReceived", json!({ "requestId": "3", "response": { "status": 404 } })), t0);
        r.note(&asked("4", "Fetch", "GET", "https://x.test/api/search"), t0);
        r.note(&ev("Network.loadingFailed", json!({ "requestId": "4", "errorText": "net::ERR_ABORTED", "canceled": true })), t0);
        r.note(&asked("6", "Document", "GET", "https://x.test/admin"), t0);
        r.note(&ev("Network.responseReceived", json!({ "requestId": "6", "response": { "status": 401, "headers": { "WWW-Authenticate": "Basic realm=\"admin\"" } } })), t0);
        r.note(&asked("5", "Fetch", "GET", "https://x.test/api/ok"), t0);
        r.note(&ev("Network.responseReceived", json!({ "requestId": "5", "response": { "status": 200 } })), t0);
        assert_eq!(r.failed[..2], ["POST https://x.test/api/save?…: answered 500", "GET https://x.test/api/list: net::ERR_CONNECTION_REFUSED"]);
        assert!(r.failed[2].starts_with("GET https://x.test/admin: answered 401; the site asks for a username and password"), "{:?}", r.failed);
        assert_eq!(r.failed.len(), 3);
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + Duration::from_secs(5)), Wait::Requests);
    }

    #[test]
    fn a_request_the_page_drops_ends_and_one_from_before_the_step_is_not_waited_for() {
        let t0 = Instant::now();
        let mut r = StepRequests::new("top".into(), t0);
        r.note(&ev("Network.requestWillBeSent", json!({ "requestId": "1", "type": "XHR", "frameId": "top" })), t0);
        r.note(&ev("Network.loadingFailed", json!({ "requestId": "1" })), t0);
        r.note(&ev("Network.loadingFinished", json!({ "requestId": "unknown" })), t0 + Duration::from_secs(5));
        assert_eq!(r.wait(t0, Duration::ZERO, t0 + QUIET), Wait::Done);
    }
}
