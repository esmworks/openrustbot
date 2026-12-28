//! How a bot's browser and its tabs end. A page writes down what it holds as it is left (`beforeunload`, `pagehide`):
//! some sites save a sign-in only then. A tab or a browser closed over DevTools does not run all of that, so the page is
//! left for an empty one first, as a person going elsewhere leaves it, and closed after.

use crate::browser::Session;
use crate::browser_devtools::Devtools;
use anyhow::bail;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::process::Child;
use tokio_tungstenite::tungstenite::Message;

/// How long pages may take to be left, all of them together: one that hangs is closed as it is.
const LEAVE: Duration = Duration::from_secs(2);
const EMPTY: &str = "about:blank";

/// Leaves tab `tab`, about to be closed.
pub(crate) async fn leave(s: &mut Session, tab: &str) {
    let left = async {
        if tab == s.target {
            leave_own(s).await
        } else {
            match s.shown() {
                Some((devtools, _)) => leave_other(&devtools, tab).await,
                None => Ok(()),
            }
        }
    };
    told(tokio::time::timeout(LEAVE, left).await);
}

/// Leaves every tab of the bot's, its browser about to be closed.
async fn leave_all(s: &mut Session) {
    let left = async {
        let open = crate::browser_tabs::open_ids(s).await?;
        let shown = s.shown();
        let others = shown.iter().flat_map(|(devtools, on)| open.iter().filter(move |t| *t != on).map(move |t| leave_other(devtools, t)));
        let (own, _) = tokio::join!(leave_own(s), futures_util::future::join_all(others));
        own
    };
    told(tokio::time::timeout(LEAVE, left).await);
}

fn told(left: Result<anyhow::Result<()>, tokio::time::error::Elapsed>) {
    match left {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::debug!("a page was closed without being left: {e:#}"),
        Err(_) => tracing::debug!("a page took too long to be left; it is closed as it is"),
    }
}

/// Leaves the tab the bot is on. The browser answers before the page has changed, and lets go of a close that comes in
/// between, so the change is waited for.
async fn leave_own(s: &mut Session) -> anyhow::Result<()> {
    s.call("Page.navigate", json!({ "url": EMPTY })).await?;
    loop {
        let tree = s.call("Page.getFrameTree", json!({})).await?;
        if tree.pointer("/frameTree/frame/url").and_then(Value::as_str) == Some(EMPTY) {
            return Ok(());
        }
        s.pump(Duration::from_millis(10)).await?;
    }
}

/// Leaves a tab the bot is not on, over a connection of its own, and waits for its page to change ([`leave_own`]).
async fn leave_other(devtools: &Devtools, tab: &str) -> anyhow::Result<()> {
    let mut ws = devtools.open(tab).await?;
    for (id, method, params) in [(1, "Page.enable", json!({})), (2, "Page.navigate", json!({ "url": EMPTY }))] {
        ws.send(Message::Text(json!({ "id": id, "method": method, "params": params }).to_string().into())).await?;
    }
    while let Some(message) = ws.next().await {
        let Message::Text(text) = message? else { continue };
        let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
        let refused = v.pointer("/error/message").or(v.pointer("/result/errorText")).filter(|_| v.get("id").and_then(Value::as_u64) == Some(2));
        if let Some(why) = refused.and_then(Value::as_str) {
            bail!("The tab did not go to an empty page: {why}");
        }
        let frame = v.pointer("/params/frame").filter(|_| v.get("method").and_then(Value::as_str) == Some("Page.frameNavigated"));
        if frame.is_some_and(|f| f.get("parentId").is_none() && f.get("url").and_then(Value::as_str) == Some(EMPTY)) {
            let _ = ws.close(None).await;
            return Ok(());
        }
        // A page that asks whether to be left is left; any other question is answered no, as in the bot's own tab.
        if v.get("method").and_then(Value::as_str) == Some("Page.javascriptDialogOpening") {
            let accept = matches!(v.pointer("/params/type").and_then(Value::as_str), Some("alert" | "beforeunload"));
            ws.send(Message::Text(json!({ "id": 3, "method": "Page.handleJavaScriptDialog", "params": { "accept": accept } }).to_string().into())).await?;
        }
    }
    bail!("The tab closed its connection.")
}

impl Session {
    /// Ends the browser. One that still answers is asked to close first, so it writes the cookies and the pages' own
    /// storage it holds to its profile: ended outright it loses them, and the bot is signed out of what it signed in
    /// to last. The Chrome on the bot's computer is only let go, its pages as they are.
    pub(crate) async fn kill(mut self) {
        // Taken first: the browser may close its connection before it answers, which marks the session broken.
        let works = !self.is_broken();
        if works && !self.desktop() {
            leave_all(&mut self).await;
        }
        let answers = works && self.local.is_some();
        if answers {
            let _ = tokio::time::timeout(Duration::from_secs(2), self.call("Browser.close", json!({}))).await;
        }
        match self.local.as_mut() {
            Some((child, pid)) if answers => {
                engine::platform::close_led(child).await;
                // What it started and left running ends with it.
                engine::platform::kill_group(*pid);
            }
            Some((child, pid)) => stop(child, *pid).await,
            None => {
                let _ = self.ws.close(None).await;
            }
        }
        if let Some(tabs) = self.engine.take() {
            tabs.close();
        }
    }
}

/// Ends the browser and everything it started: they share the process group the browser leads.
pub(crate) async fn stop(child: &mut Child, pid: u32) {
    engine::platform::kill_group(pid);
    let _ = child.kill().await;
    let _ = child.wait().await;
}
