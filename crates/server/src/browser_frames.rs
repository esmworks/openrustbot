//! Frames inside a page: parts of it that are documents of their own, often of another site, such as a payment
//! provider's card fields, an embedded sign-in box or a form a site puts in. The page reader reads each frame a person
//! can see after the page's own document and numbers its elements on from the page's; a step on one of them runs in
//! its frame, and a press lands at its place in the tab's window. The browser runs a frame of another site apart from
//! the page; once asked (`Target.setAutoAttach`) it opens a session for each such frame over the tab's connection,
//! which is how the server reaches into it.
//!
//! A frame is read only where its element in the document around it is in sight, so a hidden frame cannot slip the
//! bot words the person never sees. A frame that asks whether a person is there is left out: passing it is the
//! browser's own work (`browser_check`) or the person's, never the bot's.

use crate::browser::{Session, gone, text_of};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::time::Duration;

/// Frames read with a page at most, how deep inside frames, and elements numbered in each.
const FRAMES_MAX: usize = 12;
const DEPTH_MAX: usize = 3;
pub(crate) const ELEMENTS_MAX: usize = 80;

/// A frame of the page, as the server reaches it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Frame {
    /// The DevTools session of the frame the browser runs apart; none when it runs with the tab.
    pub session: Option<String>,
    pub id: String,
    /// Where its document is, as the browser said when the page was read.
    pub url: String,
    /// The site the frame is told by (see [`site_of`]).
    pub site: String,
    /// The way in from the tab's document, outermost first: each frame's element in the document around it. Where it
    /// is in the window is found along it again for each press, since a scroll moves it.
    pub way: Vec<Hop>,
}

/// One step of the way into a frame: frame `frame`'s element in the document of frame `parent`, which runs in
/// `session` (none: with the tab).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hop {
    pub session: Option<String>,
    pub parent: String,
    pub frame: String,
}

impl Session {
    /// [`Session::evaluate`] in `frame`'s document, in the server's own world there; none is the tab's own document.
    /// A handle it gives is kept as the frame's, so calls on it go there (see [`Session::call`]).
    pub(crate) async fn evaluate_in(&mut self, frame: Option<&Frame>, params: Value) -> anyhow::Result<Value> {
        let Some(frame) = frame else { return self.evaluate(params).await };
        let session = frame.session.clone();
        // The same name in the same document gives the same world, so nothing of it is kept here.
        let made = self.call_in(session.as_deref(), "Page.createIsolatedWorld", json!({ "frameId": frame.id, "worldName": "orb" })).await?;
        let world = made.get("executionContextId").and_then(Value::as_i64).context("The frame gave no world for the server's scripts.")?;
        let mut params = params;
        if let Some(o) = params.as_object_mut() {
            o.insert("contextId".to_owned(), json!(world));
        }
        let r = self.call_in(session.as_deref(), "Runtime.evaluate", params).await?;
        if let Some(object) = r.pointer("/result/objectId").and_then(Value::as_str) {
            self.objects.insert(object.to_owned(), frame.clone());
        }
        Ok(r)
    }

    /// [`Session::evaluate`] where element `n` of the last read is: in its frame, or in the tab's own document. A
    /// frame gone since tells the element as gone.
    pub(crate) async fn evaluate_at(&mut self, n: u64, params: Value) -> anyhow::Result<Value> {
        let frame = self.placed.get(&n).cloned();
        let done = self.evaluate_in(frame.as_ref(), params).await;
        if frame.is_some() { done.with_context(|| gone(n)) } else { done }
    }

    /// [`Session::eval`] in `frame`'s document; none is the tab's own.
    pub(crate) async fn eval_in(&mut self, frame: Option<&Frame>, expression: &str) -> anyhow::Result<String> {
        let r = self.evaluate_in(frame, json!({ "expression": expression, "returnByValue": true, "awaitPromise": true })).await?;
        text_of(&r)
    }

    /// [`Session::eval`] where element `n` of the last read is (see [`Session::evaluate_at`]).
    pub(crate) async fn eval_at(&mut self, n: u64, expression: &str) -> anyhow::Result<String> {
        let frame = self.placed.get(&n).cloned();
        let done = self.eval_in(frame.as_ref(), expression).await;
        if frame.is_some() { done.with_context(|| gone(n)) } else { done }
    }
}

/// The session of a frame the browser runs apart, and whether the frames inside it are asked for too.
#[derive(Clone, Debug)]
pub(crate) struct Child {
    pub session: String,
    pub watched: bool,
}

/// Asks the browser for a session for each frame of another site in `session`'s document (none: the tab's), without
/// holding the frame back until it is answered.
pub(crate) async fn watch(s: &mut Session, session: Option<&str>) {
    let ask = json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true, "filter": [{ "type": "iframe" }] });
    if let Err(e) = s.call_in(session, "Target.setAutoAttach", ask).await {
        tracing::debug!("the browser keeps the page's frames to itself: {e:#}");
    }
}

/// Keeps the sessions of frames as they come and go. True when the event is not the tab's own: a frame's loads,
/// navigations and requests say nothing of the tab's document.
pub(crate) fn note(s: &mut Session, event: &Value) -> bool {
    let session = |e: &Value| e.pointer("/params/sessionId").and_then(Value::as_str).map(str::to_owned);
    match event["method"].as_str() {
        Some("Target.attachedToTarget") => {
            if event.pointer("/params/targetInfo/type").and_then(Value::as_str) == Some("iframe")
                && let Some(id) = session(event)
                && !s.children.iter().any(|c| c.session == id)
            {
                s.children.push(Child { session: id, watched: false });
            }
            true
        }
        Some("Target.detachedFromTarget") => {
            if let Some(id) = session(event) {
                s.children.retain(|c| c.session != id);
                s.objects.retain(|_, f| f.session.as_deref() != Some(id.as_str()));
            }
            true
        }
        // A press meant to open a file picker opened it in the frame.
        Some("Page.fileChooserOpened") if event.get("sessionId").is_some() => {
            s.chooser = picker(event);
            true
        }
        _ => event.get("sessionId").is_some(),
    }
}

/// A file field whose picker was caught before it showed, and the session of the frame it is in; none is the tab's own.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picker {
    pub session: Option<String>,
    pub node: i64,
}

/// The field a caught picker is for, from the browser's word of it.
pub(crate) fn picker(event: &Value) -> Option<Picker> {
    let node = event.pointer("/params/backendNodeId").and_then(Value::as_i64)?;
    Some(Picker { session: event.get("sessionId").and_then(Value::as_str).map(str::to_owned), node })
}

/// Has file pickers a press on element `n` opens caught before they show, or shown as usual again: in the tab's document
/// and in the frames around the element, as each frame the browser runs apart catches only its own.
pub(crate) async fn catch_pickers(s: &mut Session, n: u64, caught: bool) -> anyhow::Result<()> {
    let mut sessions: Vec<Option<String>> = vec![None];
    if let Some(frame) = s.placed.get(&n) {
        for session in frame.way.iter().map(|hop| &hop.session).chain([&frame.session]) {
            if !sessions.contains(session) {
                sessions.push(session.clone());
            }
        }
    }
    let mut failed = None;
    for session in &sessions {
        let done = catch_in(s, session.as_deref(), caught).await;
        // Let go of in every frame, also after one that does not answer: a picker left caught opens for no one.
        if caught {
            done?;
        } else if let Err(e) = done {
            failed.get_or_insert(e);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// [`catch_pickers`] in one session; none is the tab's own.
async fn catch_in(s: &mut Session, session: Option<&str>, caught: bool) -> anyhow::Result<()> {
    // The tab tells its page's events all along; a frame's are asked for only while its picker is waited for.
    if caught && session.is_some() {
        s.call_in(session, "Page.enable", json!({})).await?;
    }
    s.call_in(session, "Page.setInterceptFileChooserDialog", json!({ "enabled": caught })).await?;
    if !caught && session.is_some() {
        s.call_in(session, "Page.disable", json!({})).await?;
    }
    Ok(())
}

/// Where point `at` of element `n`'s own document is in the tab's window, found along the way into its frame just
/// before the press: each frame's element is brought into view in the document around it where the point is out of
/// sight there, and something of that document lying over the frame at the point fails the press, named.
pub(crate) async fn to_window(s: &mut Session, n: u64, at: (f64, f64)) -> anyhow::Result<(f64, f64)> {
    let Some(frame) = s.placed.get(&n).cloned() else { return Ok(at) };
    let mut at = at;
    for hop in frame.way.iter().rev() {
        let v = through(s, hop, at).await.with_context(|| gone(n))?;
        if let Some(cover) = v.get("cover").and_then(Value::as_str) {
            bail!("{}", crate::browser_press::covered(n, cover));
        }
        at = v.get("x").and_then(Value::as_f64).zip(v.get("y").and_then(Value::as_f64)).with_context(|| gone(n))?;
    }
    Ok(at)
}

/// Runs `function` on frame `hop.frame`'s element in the server's own world of the document around it, with `args`.
async fn on_owner(s: &mut Session, hop: &Hop, function: &str, args: Value) -> anyhow::Result<Value> {
    let session = hop.session.as_deref();
    let owner = s.call_in(session, "DOM.getFrameOwner", json!({ "frameId": hop.frame })).await?;
    let node = owner.get("backendNodeId").and_then(Value::as_i64).context("The frame has no element.")?;
    let made = s.call_in(session, "Page.createIsolatedWorld", json!({ "frameId": hop.parent, "worldName": "orb" })).await?;
    let world = made.get("executionContextId").and_then(Value::as_i64).context("The frame gave no world.")?;
    let resolved = s.call_in(session, "DOM.resolveNode", json!({ "backendNodeId": node, "executionContextId": world })).await?;
    let object = resolved.pointer("/object/objectId").and_then(Value::as_str).context("The frame's element is gone.")?.to_owned();
    let r = s.call_in(session, "Runtime.callFunctionOn", json!({ "objectId": object, "returnByValue": true, "functionDeclaration": function, "arguments": args })).await;
    let _ = s.call_in(session, "Runtime.releaseObject", json!({ "objectId": object })).await;
    Ok(r?.pointer("/result/value").cloned().unwrap_or(Value::Null))
}

/// Point `at` of the frame's document as a point of the document around it (see [`to_window`]).
async fn through(s: &mut Session, hop: &Hop, at: (f64, f64)) -> anyhow::Result<Value> {
    on_owner(s, hop, THROUGH, json!([{ "value": at.0 }, { "value": at.1 }])).await
}

/// Run on a frame's element with a point of the frame's document: the point in this document, the frame brought into
/// view first where it is not; or `{ cover }`, naming the outermost part of this document over the frame there.
const THROUGH: &str = "function (x, y) {
    const inside = () => { const r = this.getBoundingClientRect(); const s = getComputedStyle(this);
        return [r.left + this.clientLeft + (parseFloat(s.paddingLeft) || 0) + x, r.top + this.clientTop + (parseFloat(s.paddingTop) || 0) + y]; };
    let [px, py] = inside();
    if (px < 0 || py < 0 || px >= innerWidth || py >= innerHeight) {
        scrollBy({ left: px - innerWidth / 2, top: py - innerHeight / 2, behavior: 'instant' });
        [px, py] = inside();
    }
    let hit = document.elementFromPoint(px, py);
    while (hit && hit.shadowRoot) { const inner = hit.shadowRoot.elementFromPoint(px, py); if (!inner || inner === hit) break; hit = inner; }
    if (hit === this) return { x: px, y: py };
    if (!hit) return { cover: 'the edge of the window' };
    let outer = hit;
    while (outer.parentElement && !outer.parentElement.contains(this)) outer = outer.parentElement;
    const words = (outer.getAttribute('aria-label') || outer.innerText || '').replace(/\\s+/g, ' ').trim().slice(0, 80);
    return { cover: outer.tagName.toLowerCase() + (words ? ' \"' + words + '\"' : '') };
}";

/// The origins (scheme, host and port) of the frames elements `numbers` of the last read are in, each once; the
/// page's own elements give none.
pub(crate) fn origins(s: &Session, numbers: impl IntoIterator<Item = u64>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in numbers {
        if let Some(f) = s.placed.get(&n) {
            let origin = url::Url::parse(&f.url).map(|u| u.origin().ascii_serialization()).unwrap_or_else(|_| f.url.clone());
            if !out.contains(&origin) {
                out.push(origin);
            }
        }
    }
    out
}

/// The frames whose elements the last read numbered, each once.
pub(crate) fn read(s: &Session) -> Vec<Frame> {
    let mut out: Vec<Frame> = vec![];
    for f in s.placed.values() {
        if !out.iter().any(|o| o.session == f.session && o.id == f.id) {
            out.push(f.clone());
        }
    }
    out
}

/// Where `frame`'s document is now, as the browser says, not as its script does; empty when it is gone.
pub(crate) async fn url_now(s: &mut Session, frame: &Frame) -> String {
    let Ok(tree) = s.call_in(frame.session.as_deref(), "Page.getFrameTree", json!({})).await else { return String::new() };
    let mut all = vec![];
    walk(tree.get("frameTree").unwrap_or(&Value::Null), &frame.session, &mut all);
    all.into_iter().find(|f| f.id == frame.id).map(|f| f.url).unwrap_or_default()
}

/// A frame as the browser lists it.
struct Listed {
    session: Option<String>,
    id: String,
    parent: Option<String>,
    url: String,
}

fn walk(tree: &Value, session: &Option<String>, out: &mut Vec<Listed>) {
    let frame = &tree["frame"];
    if let Some(id) = frame["id"].as_str() {
        let listed = Listed {
            session: session.clone(),
            id: id.to_owned(),
            parent: frame["parentId"].as_str().map(str::to_owned),
            url: frame["url"].as_str().unwrap_or_default().to_owned(),
        };
        // The frame a session runs apart is listed by the tab as well when the browser runs it there after all; the
        // session that runs it is where it is reached.
        match out.iter_mut().find(|f| f.id == listed.id) {
            Some(known) if known.session.is_none() => *known = listed,
            Some(_) => {}
            None => out.push(listed),
        }
    }
    for child in tree["childFrames"].as_array().into_iter().flatten() {
        walk(child, session, out);
    }
}

/// Every frame of the tab as the browser lists it, the sessions of frames of other sites found since asked for theirs
/// first; and the tab's own frame.
async fn listed(s: &mut Session) -> (Option<String>, Vec<Listed>) {
    // A frame of another site found since is asked for the frames inside it, and they are given a moment to come.
    let new: Vec<String> = s.children.iter().filter(|c| !c.watched).map(|c| c.session.clone()).collect();
    for id in &new {
        watch(s, Some(id)).await;
        if let Some(c) = s.children.iter_mut().find(|c| &c.session == id) {
            c.watched = true;
        }
    }
    if !new.is_empty() {
        let _ = s.pump(Duration::from_millis(50)).await;
    }
    let sessions: Vec<Option<String>> = std::iter::once(None).chain(s.children.iter().map(|c| Some(c.session.clone()))).collect();
    let mut all = vec![];
    let mut top = None;
    for session in sessions {
        let Ok(tree) = s.call_in(session.as_deref(), "Page.getFrameTree", json!({})).await else { continue };
        if session.is_none() {
            top = tree.pointer("/frameTree/frame/id").and_then(Value::as_str).map(str::to_owned);
        }
        walk(tree.get("frameTree").unwrap_or(&Value::Null), &session, &mut all);
    }
    (top, all)
}

/// The site frame `id` is told by: its own host; for a document a frame of the page wrote (about:blank, srcdoc), the
/// host of the nearest frame around it that has one, since it is that frame's to write; and the page itself where
/// that is the tab's own document.
fn site_of(all: &[Listed], id: &str) -> String {
    let mut at = all.iter().find(|f| f.id == id);
    // As many steps out as there are frames: a list that names a frame inside itself ends here all the same.
    for _ in 0..all.len() {
        let Some(frame) = at else { break };
        let Some(parent) = &frame.parent else { break };
        if let Some(host) = url::Url::parse(&frame.url).ok().and_then(|u| u.host_str().map(str::to_owned)) {
            return host;
        }
        at = all.iter().find(|f| &f.id == parent);
    }
    "the page itself".to_owned()
}

/// The frames of the page a person can see, each after the frame around it, outermost first.
pub(crate) async fn shown(s: &mut Session) -> Vec<Frame> {
    let (top, all) = listed(s).await;
    let Some(top) = top else { return vec![] };
    let mut out: Vec<Frame> = vec![];
    let mut around: Vec<(String, Option<String>, Vec<Hop>)> = vec![(top, None, vec![])];
    for _ in 0..DEPTH_MAX {
        let mut inner = vec![];
        for (parent, parent_session, way) in &around {
            let children: Vec<(Option<String>, String, String)> =
                all.iter().filter(|f| f.parent.as_deref() == Some(parent.as_str())).map(|f| (f.session.clone(), f.id.clone(), f.url.clone())).collect();
            for (session, id, url) in children {
                if out.len() >= FRAMES_MAX {
                    return out;
                }
                if !readable(&url) {
                    continue;
                }
                let hop = Hop { session: parent_session.clone(), parent: parent.clone(), frame: id.clone() };
                if on_owner(s, &hop, &IN_SIGHT.replace("KEPT_BACK", &crate::browser_layers::kept_back()), json!([])).await.ok().is_none_or(|v| v != Value::Bool(true)) {
                    continue;
                }
                let mut way = way.clone();
                way.push(hop);
                let site = site_of(&all, &id);
                let frame = Frame { session, id, url, site, way };
                inner.push((frame.id.clone(), frame.session.clone(), frame.way.clone()));
                out.push(frame);
            }
        }
        around = inner;
    }
    out
}

/// Every frame of the tab but its own, seen or not, however many and however deep: what a guard looks through, since
/// a frame left out of what the bot reads is still on the page.
async fn every(s: &mut Session) -> Vec<Frame> {
    let (top, all) = listed(s).await;
    all.iter()
        .filter(|f| Some(&f.id) != top.as_ref() && f.parent.is_some())
        .map(|f| Frame { session: f.session.clone(), id: f.id.clone(), url: f.url.clone(), site: site_of(&all, &f.id), way: vec![] })
        .collect()
}

/// Run on a frame's element: whether a person can see it. Neither it nor anything around it is hidden, and together
/// they are not near see-through; it has room once what an element around it that does not scroll cuts off is taken
/// away, and that room is where the page reaches (a frame put far off its edge is not); and where it is in the window,
/// the page's own hit-testing finds it at one of a few points, which a frame cut away by `clip-path` or `clip` fails.
/// Something of the page lying over it does not hide it: a person can move that, and a press there is refused,
/// naming it ([`to_window`]).
const IN_SIGHT: &str = "function () {
    if (!this.isConnected || KEPT_BACK(this)) return false;
    const r = this.getBoundingClientRect();
    let [l, t, rt, b] = [r.left, r.top, r.right, r.bottom];
    let opacity = 1, fixed = false;
    for (let e = this; e && e.nodeType === 1; e = e.parentElement || (e.getRootNode && e.getRootNode().host) || null) {
        if (e.hidden || e.inert) return false;
        const s = getComputedStyle(e);
        if (s.display === 'none' || s.visibility === 'hidden' || s.visibility === 'collapse' || s.contentVisibility === 'hidden') return false;
        opacity *= parseFloat(s.opacity);
        if (!(opacity >= 0.1)) return false;
        if (e !== this && !fixed && e !== document.body && e !== document.documentElement) {
            const a = e.getBoundingClientRect();
            const cuts = o => o === 'hidden' || o === 'clip';
            if (s.overflowX !== 'visible' && a.width < 2) return false;
            if (s.overflowY !== 'visible' && a.height < 2) return false;
            if (cuts(s.overflowX)) { l = Math.max(l, a.left); rt = Math.min(rt, a.right); }
            if (cuts(s.overflowY)) { t = Math.max(t, a.top); b = Math.min(b, a.bottom); }
        }
        if (s.position === 'fixed') fixed = true;
    }
    if (rt - l < 2 || b - t < 2) return false;
    if (fixed) {
        if (rt <= 0 || b <= 0 || l >= innerWidth || t >= innerHeight) return false;
    } else {
        const root = document.scrollingElement || document.documentElement;
        const w = Math.max(root.scrollWidth, innerWidth), h = Math.max(root.scrollHeight, innerHeight);
        const [x0, x1] = getComputedStyle(root).direction === 'rtl' ? [innerWidth - w, innerWidth] : [0, w];
        if (rt + scrollX <= x0 || l + scrollX >= x1 || b + scrollY <= 0 || t + scrollY >= h) return false;
    }
    if (getComputedStyle(this).pointerEvents === 'none') return true;
    const scope = this.getRootNode().elementsFromPoint ? this.getRootNode() : document;
    const points = [[0.5, 0.5], [0.2, 0.2], [0.8, 0.2], [0.2, 0.8], [0.8, 0.8]]
        .map(([fx, fy]) => [l + (rt - l) * fx, t + (b - t) * fy])
        .filter(([x, y]) => x >= 0 && y >= 0 && x < innerWidth && y < innerHeight);
    return !points.length || points.some(([x, y]) => scope.elementsFromPoint(x, y).includes(this));
}";

/// Whether a frame at `url` is read: a web page or a document the page wrote itself, and not a check whether a
/// person is there.
fn readable(url: &str) -> bool {
    if url == "about:srcdoc" || url == "about:blank" {
        return true;
    }
    let Ok(u) = url::Url::parse(url) else { return false };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
    let check = ["challenges.cloudflare.com", "hcaptcha.com", "recaptcha.net", "captcha-delivery.com", "arkoselabs.com", "funcaptcha.com"];
    let checks = check.iter().any(|c| host == *c || host.ends_with(&format!(".{c}")));
    !(checks || u.path().contains("/recaptcha/") || u.path().contains("_Incapsula_Resource"))
}

/// The site a frame is told by: its host, or the page itself for a document the page wrote.
pub(crate) fn site(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| "the page itself".to_owned())
}

/// Reads each frame a person can see into `read`, the page's own read: its elements numbered on from the page's and
/// marked with the frame's site, and its words after the page's under the site's name.
pub(crate) async fn read_into(s: &mut Session, read: &mut Value) {
    s.placed.clear();
    for frame in shown(s).await {
        let script = crate::browser_reader::reader(s.next_n, ELEMENTS_MAX);
        let Ok(raw) = s.eval_in(Some(&frame), &script).await else { continue };
        let Ok(got) = serde_json::from_str::<Value>(&raw) else { continue };
        if let Some(next) = got.get("next").and_then(Value::as_u64) {
            s.next_n = s.next_n.max(next);
        }
        let site = frame.site.clone();
        let mut elements = got.get("elements").and_then(Value::as_array).cloned().unwrap_or_default();
        for e in &mut elements {
            if let Some(n) = e.get("n").and_then(Value::as_u64) {
                s.placed.insert(n, frame.clone());
            }
            if let Some(o) = e.as_object_mut() {
                o.insert("frame".to_owned(), json!(site));
            }
        }
        if let Some(list) = read.get_mut("elements").and_then(Value::as_array_mut) {
            list.extend(elements);
        }
        let away = got.get("away").and_then(Value::as_array).cloned().unwrap_or_default();
        if let Some(list) = read.get_mut("away").and_then(Value::as_array_mut) {
            list.extend(away);
        }
        let words = got.get("text").and_then(Value::as_str).unwrap_or_default().trim();
        if !words.is_empty() {
            let before = read.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
            read["text"] = json!(format!("{before}\n\n[In a frame of {site}]\n{words}"));
        }
    }
}

/// Runs `expression` in the tab's own document and in every frame of it, seen or not; what each gave, the tab's
/// first. The guards ask with it, and a secret in a frame kept out of sight is on the page all the same.
pub(crate) async fn eval_everywhere(s: &mut Session, expression: &str) -> anyhow::Result<Vec<String>> {
    let mut out = vec![s.eval(expression).await?];
    for frame in every(s).await {
        if let Ok(v) = s.eval_in(Some(&frame), expression).await {
            out.push(v);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_that_asks_whether_a_person_is_there_is_not_read() {
        assert!(readable("https://js.stripe.com/v3/elements-inner-card.html"));
        assert!(readable("about:srcdoc"));
        assert!(!readable("https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/b/turnstile/if/ov2"));
        assert!(!readable("https://www.google.com/recaptcha/api2/anchor?k=x"));
        assert!(!readable("https://newassets.hcaptcha.com/captcha/v1/x/static/hcaptcha.html"));
        assert!(!readable("chrome-extension://abc/page.html"));
        assert!(!readable("javascript:alert(1)"));
    }

    #[test]
    fn a_document_a_frame_wrote_is_told_by_the_site_of_the_frame_around_it() {
        let tab = json!({ "frame": { "id": "top", "url": "https://shop.test/" }, "childFrames": [
            { "frame": { "id": "own", "parentId": "top", "url": "about:srcdoc" } },
            { "frame": { "id": "ad", "parentId": "top", "url": "https://ads.test/x" }, "childFrames": [
                { "frame": { "id": "blank", "parentId": "ad", "url": "about:blank" }, "childFrames": [
                    { "frame": { "id": "deeper", "parentId": "blank", "url": "about:srcdoc" } }
                ] }
            ] }
        ] });
        let mut all = vec![];
        walk(&tab, &None, &mut all);
        assert_eq!(site_of(&all, "own"), "the page itself");
        assert_eq!(site_of(&all, "ad"), "ads.test");
        assert_eq!(site_of(&all, "blank"), "ads.test");
        assert_eq!(site_of(&all, "deeper"), "ads.test");
    }

    #[test]
    fn a_frame_the_session_runs_apart_is_reached_there_though_the_tab_lists_it_too() {
        let tab = json!({ "frame": { "id": "top", "url": "https://shop.test/" }, "childFrames": [{ "frame": { "id": "pay", "parentId": "top", "url": "https://pay.test/" } }] });
        let apart = json!({ "frame": { "id": "pay", "parentId": "top", "url": "https://pay.test/" } });
        let mut all = vec![];
        walk(&tab, &None, &mut all);
        walk(&apart, &Some("s1".to_owned()), &mut all);
        let pay: Vec<&Listed> = all.iter().filter(|f| f.id == "pay").collect();
        assert_eq!(pay.len(), 1);
        assert_eq!(pay[0].session.as_deref(), Some("s1"));
        assert_eq!(pay[0].parent.as_deref(), Some("top"));
    }
}
