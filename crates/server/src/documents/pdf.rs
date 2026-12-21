//! A page printed to a PDF by the server's own headless browser, the one a bot's page is looked at with
//! (`apps::preview`). The page is set into a blank tab, so it is served from nowhere: it may load no document but
//! itself, and reaches nothing but the hosts pages load libraries and fonts from. The PDF is read from the browser in
//! pieces, as a large one would not fit one message.

use super::Paper;
use crate::App;
use crate::apps::preview::{Browser, settle};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::time::Duration;

/// How long the page's pictures and fonts are waited for before it is printed as it is.
const READY: u64 = 8000;
/// How long printing may take: a document of hundreds of pages takes the browser well over a usual call's time.
const PRINTING: Duration = Duration::from_secs(300);

/// Waits for the page's fonts and pictures, at most [`READY`] milliseconds.
const READY_SCRIPT: &str = r#"Promise.race([
  Promise.all([document.fonts ? document.fonts.ready : null, ...[...document.images].filter((i) => !i.complete).map((i) => new Promise((r) => { i.onload = i.onerror = r; }))]),
  new Promise((r) => setTimeout(r, READY_MS)),
]).then(() => true)"#;

/// `numbers` puts each page's number and their count at its foot.
pub async fn print(app: &App, html: &str, paper: &Paper, numbers: bool) -> anyhow::Result<Vec<u8>> {
    let mut browser = Browser::open(app, None, "about:blank").await?;
    let printed = run(&mut browser, html, paper, numbers).await;
    browser.close().await;
    printed
}

async fn run(browser: &mut Browser, html: &str, paper: &Paper, numbers: bool) -> anyhow::Result<Vec<u8>> {
    let cdp = &mut browser.cdp;
    for method in ["Page.enable", "Runtime.enable", "Network.enable"] {
        cdp.call(method, json!({})).await?;
    }
    // Every document the page would load, a frame's or one in its place, is refused: only the blank tab is its own.
    cdp.call("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*", "resourceType": "Document", "requestStage": "Request" }] })).await?;
    let tree = cdp.call("Page.getFrameTree", json!({})).await?;
    let frame = tree.pointer("/frameTree/frame/id").and_then(Value::as_str).context("The browser has no page frame.")?.to_owned();
    cdp.call("Page.setDocumentContent", json!({ "frameId": frame, "html": html })).await?;
    settle(cdp, Duration::from_millis(500)).await?;
    let ready = READY_SCRIPT.replace("READY_MS", &READY.to_string());
    cdp.call("Runtime.evaluate", json!({ "expression": ready, "awaitPromise": true, "returnByValue": true, "timeout": READY + 2000 })).await?;
    if !cdp.strayed.is_empty() {
        bail!("The page tried to open {} in place of itself; a document keeps to its own content.", cdp.strayed.join(", "));
    }
    let (w, h) = paper.inches();
    let mut ask = json!({
        "printBackground": true,
        "preferCSSPageSize": true,
        "paperWidth": w,
        "paperHeight": h,
        "marginTop": 0.75,
        "marginBottom": 0.75,
        "marginLeft": 0.75,
        "marginRight": 0.75,
        "transferMode": "ReturnAsStream",
    });
    if numbers && let Some(ask) = ask.as_object_mut() {
        ask.insert("displayHeaderFooter".into(), json!(true));
        ask.insert("headerTemplate".into(), json!("<span></span>"));
        ask.insert(
            "footerTemplate".into(),
            json!(
                "<div style=\"width:100%;text-align:center;font-size:8pt;color:#888;font-family:Arial,sans-serif\"><span class=\"pageNumber\"></span> / <span class=\"totalPages\"></span></div>"
            ),
        );
    }
    let printed = cdp.call_within("Page.printToPDF", ask, PRINTING).await?;
    let stream = printed.get("stream").and_then(Value::as_str).context("The browser gave no PDF.")?.to_owned();
    let mut pdf = Vec::new();
    loop {
        let piece = cdp.call("IO.read", json!({ "handle": stream, "size": 1 << 20 })).await?;
        let data = piece.get("data").and_then(Value::as_str).unwrap_or_default();
        if piece.get("base64Encoded").and_then(Value::as_bool) == Some(true) {
            use base64::Engine;
            pdf.extend(base64::engine::general_purpose::STANDARD.decode(data)?);
        } else {
            pdf.extend_from_slice(data.as_bytes());
        }
        if pdf.len() as u64 > crate::files::MAX_BYTES {
            bail!("The PDF is larger than {} MB, more than a chat holds; make it shorter or its pictures smaller.", crate::files::MAX_BYTES >> 20);
        }
        if piece.get("eof").and_then(Value::as_bool) != Some(false) {
            break;
        }
    }
    let _ = cdp.call("IO.close", json!({ "handle": stream })).await;
    if !pdf.starts_with(b"%PDF") {
        bail!("The browser did not give a PDF.");
    }
    Ok(pdf)
}
