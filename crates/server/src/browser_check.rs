//! Pages that ask whether a person is there: a site's bot check, or a CAPTCHA. The browser goes as far as a person's
//! own hand would, once for each document and in this order: a waiting page ("Just a moment...") is given its seconds;
//! a box with a checkbox is given the seconds it needs to pass by itself (an early click reads as a bot) and then one
//! click; a vendor's control that fills while it is held is pressed and held once. A picture puzzle is never answered,
//! neither here nor by the bot, and no outside solver is used: what still stays is handed to the person, who takes
//! control of the bot's computer in the app and passes it.
//!
//! Words only ever make the browser wait; a gesture is made only where a vendor's own markup names the card. A wrong
//! wait costs seconds, while a wrong press could hold a page's own "delete" button, and the words a check says are
//! said by ordinary pages too, in every language.

use crate::browser::Session;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The most a check is waited out on one document, across every read of it, so ten steps on one page cannot wait ten
/// times over.
const WAIT: Duration = Duration::from_secs(15);
/// How long a box gets to pass by itself before its checkbox is clicked.
const SELF_PASS: Duration = Duration::from_secs(3);
/// How long a click is given to pass the check.
const AFTER_CLICK: Duration = Duration::from_secs(6);
/// How long a held control is kept down at most: it fills only while the press lasts and starts again when let go, so
/// only a page that has already moved ends the press sooner. Then how long the page is given to pass.
const HOLD: Duration = Duration::from_secs(8);
const AFTER_HOLD: Duration = Duration::from_secs(4);
/// How often the page is looked at while a control is held, and while a check is waited out.
const HOLD_STEP: Duration = Duration::from_millis(400);
const STEP: Duration = Duration::from_secs(1);
/// How long the box is pressed down: long enough for a widget that reads the press from the element under the pointer,
/// short enough to be a click.
const PRESS_MS: std::ops::RangeInclusive<u64> = 40..=90;

/// What a page put in front of the bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wall {
    /// Nothing.
    Clear,
    /// An interstitial that clears by itself after a few seconds.
    Checking,
    /// A check that asks to be answered: a box to tick, a control to hold, a picture, a frame with no token yet.
    Check,
    /// A refusal: "Access denied", a bare 403 or 429, the site's own block page.
    Blocked,
}

/// A point in the page's viewport, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(crate) struct Point {
    x: f64,
    y: f64,
}

/// How the page looks, as `LOOK` reads it. The words are matched in the page, where the patterns are regular
/// expressions; only what they found comes back.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Look {
    /// The length of the page's visible text, up to 4000.
    text_len: usize,
    /// Which of the vendor marks the page holds, and which of the token fields are already filled.
    markers: Vec<String>,
    /// A picture puzzle's frame is shown at a usable size.
    puzzle: bool,
    /// Where a vendor's held-down control sits, when one fits on the screen.
    hold: Option<Point>,
    /// The HTTP status of the page's own response, when known.
    status: Option<u16>,
    /// Identifies the document, so the wait follows a page and not an address: the browser's id of what loaded it,
    /// which the page cannot see and which stays the same over a new connection to the tab.
    #[serde(skip)]
    doc: String,
    /// The vendor's block page names a refusal.
    block_page_words: bool,
    /// An Imperva incident, or an "Access denied" title with a reference number in the text.
    refused_with_reference: bool,
    /// The title says the visitor is refused.
    blocked_title: bool,
    /// A phrase only a check uses.
    puzzle_words: bool,
    /// What a waiting page says, in its title or its body.
    waiting_words: bool,
}

impl Look {
    fn has(&self, marker: &str) -> bool {
        self.markers.iter().any(|m| m == marker)
    }

    /// A page that is little more than its own challenge, where a token field means nothing yet.
    fn brief(&self) -> bool {
        self.text_len < 1500
    }

    /// What kind of wall the page carries, by the same marks that named it.
    fn mark(&self) -> &'static str {
        if self.has("blockPage") {
            "block-page"
        } else if self.has("hold") || self.has("holdFrame") {
            "hold"
        } else if self.has("puzzleDocument") || self.has("codeBox") {
            "puzzle"
        } else if self.has("tickBox") || self.has("tickBoxField") {
            "tick-box"
        } else if self.has("waiting") || self.has("waitingPage") || self.has("waitingBox") {
            "waiting-page"
        } else if self.has("puzzleFrameA") || self.has("puzzleFrameB") {
            "puzzle"
        } else if self.has("securityScript") {
            "small-box"
        } else {
            "generic"
        }
    }

    /// The card is one its vendor passes by holding (PerimeterX, DataDome, Imperva), where a click would only spend the
    /// one this document is allowed.
    fn held_card(&self) -> bool {
        self.has("hold") || self.has("holdFrame") || self.has("puzzleDocument")
    }
}

/// Reads a page's look into a state. Vendor markup that an ordinary page also carries counts only on a short page: a
/// challenge script is left behind after the check passed, and a long article with a CAPTCHA at its foot is a page to
/// work with, not a wall.
pub(crate) fn state(look: &Look) -> Wall {
    let has = |m: &str| look.has(m);
    let brief = look.brief();
    if look.block_page_words {
        return Wall::Blocked;
    }
    // A challenge a person answers; a puzzle always is one, a widget only while it has no token. Read before the words
    // of a refusal: a check's own page may be titled "Are you a robot?" or carry an incident id, and it is still
    // passed, or handed to the person, rather than given up.
    if look.puzzle || (brief && look.puzzle_words) || has("hold") || has("holdFrame") {
        return Wall::Check;
    }
    if brief
        && (has("codeBox")
            || has("puzzleDocument")
            || (has("puzzleFrameA") && !has("puzzleTokenA"))
            || (has("puzzleFrameB") && !has("puzzleTokenB"))
            || ((has("tickBox") || has("tickBoxField")) && !has("tickToken")))
    {
        return Wall::Check;
    }
    if look.refused_with_reference || (look.blocked_title && brief) {
        return Wall::Blocked;
    }
    if has("waiting") || has("waitingPage") || (brief && (has("waitingBox") || look.waiting_words)) {
        return Wall::Checking;
    }
    // A refusal by its status alone, read last: the checks themselves come with a 403 too, and a check read as a
    // refusal would be handed to the person untried.
    if matches!(look.status, Some(403 | 429)) && look.text_len < 3000 {
        return Wall::Blocked;
    }
    Wall::Clear
}

/// What was spent on one document: its waiting, and the gestures made. Kept with the browser's session.
#[derive(Debug, Default)]
pub(crate) struct Spent {
    doc: String,
    waited: Duration,
    clicked: bool,
    held: bool,
    /// Where the pointer was left by the last gesture, on any document of the tab.
    pointer: Option<Point>,
}

/// Elements only a challenge carries, by vendor: Cloudflare (Turnstile and its waiting page), DataDome, PerimeterX,
/// Imperva, Akamai, reCAPTCHA, hCaptcha and AWS WAF.
const LOOK: &str = r#"(() => {
  const m = {
    waiting: '#challenge-running, #challenge-stage, #cf-challenge-running, .cf-browser-verification, #cf-please-wait',
    waitingPage: 'script[src*="/cdn-cgi/challenge-platform/"][src*="/orchestrate/chl_page/"]',
    blockPage: '#cf-error-details, .cf-error-code',
    tickBox: 'iframe[src*="challenges.cloudflare.com"], .cf-turnstile',
    tickBoxField: 'input[name="cf-turnstile-response"]',
    puzzleFrameA: 'iframe[src*="recaptcha"], .g-recaptcha',
    puzzleFrameB: 'iframe[src*="hcaptcha.com"], .h-captcha',
    hold: '#px-captcha',
    holdFrame: 'iframe[src*="captcha-delivery.com"]',
    puzzleDocument: 'iframe[src*="_Incapsula_Resource"]',
    securityScript: '#sec-if-cpt-container, #sec-cpt-if, #sec-container',
    codeBox: 'body > #captcha-container',
    waitingBox: 'body > #challenge-container',
  };
  const t = { tickToken: 'input[name="cf-turnstile-response"]', puzzleTokenA: 'textarea[name="g-recaptcha-response"]', puzzleTokenB: 'textarea[name="h-captcha-response"]' };
  const seen = (s) => { try { return document.querySelector(s) !== null; } catch { return false; } };
  const markers = Object.keys(m).filter((k) => seen(m[k]));
  for (const k of Object.keys(t)) if ([...document.querySelectorAll(t[k])].some((e) => (e.value || '').length > 0)) markers.push(k);
  const title = document.title || '';
  const text = (document.body && document.body.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 4000);
  const words = title + '\n' + text;
  const puzzle = [...document.querySelectorAll('iframe')].some((e) => {
    if (!/\/recaptcha\/(?:api2|enterprise)\/bframe|hcaptcha\.com.*frame=challenge/i.test(e.src || '')) return false;
    const r = e.getBoundingClientRect();
    return r.width > 100 && r.height > 100 && getComputedStyle(e).visibility !== 'hidden';
  });
  const hold = (() => {
    for (const s of ['#px-captcha', 'iframe[src*="captcha-delivery.com"]', 'iframe[src*="_Incapsula_Resource"]'])
      for (const e of document.querySelectorAll(s)) {
        const r = e.getBoundingClientRect();
        if (r.width < 40 || r.height < 20 || r.width > 900 || r.height > 900) continue;
        if (r.left < 0 || r.top < 0 || r.right > innerWidth || r.bottom > innerHeight) continue;
        if (getComputedStyle(e).visibility === 'hidden') continue;
        return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) };
      }
    return null;
  })();
  const nav = performance.getEntriesByType('navigation')[0];
  return JSON.stringify({
    textLen: text.length,
    markers,
    puzzle,
    hold,
    status: nav && nav.responseStatus ? nav.responseStatus : null,
    blockPageWords: markers.includes('blockPage') && /blocked|error 10(?:0[0-9]|20)|access denied/i.test(words),
    refusedWithReference: /incapsula incident id/i.test(words) || (/^access denied/i.test(title) && /reference #\s*\d+/i.test(text)),
    blockedTitle: /access denied|you have been blocked|unusual traffic|request blocked|too many requests|forbidden|are you a robot|incapsula incident id|reference #\s*\d+\.[0-9a-f]+|sign in to confirm you(?:'|’)re not a bot|eri(?:ş|s)im engellendi/i.test(title),
    puzzleWords: /complete the security check/i.test(words),
    waitingWords: /just a moment|checking your browser|checking if the site connection is secure|performing security verification|verifying you are human|verifying\.\.\.|ddos-guard|please wait while we (?:verify|check)|bir dakika l(?:ü|u)tfen|(?:taray(?:ı|i)c(?:ı|i)n(?:ı|i)z|ba(?:ğ|g)lant(?:ı|i)n(?:ı|i)z) kontrol ediliyor/i.test(words) || /one more step/i.test(title),
  });
})()"#;

/// How the page in front of the bot looks; a page that cannot be read looks clear, and the bot reads what is there.
async fn look_at(s: &mut Session) -> anyhow::Result<Look> {
    let raw = s.eval(LOOK).await?;
    let mut look: Look = serde_json::from_str(&raw).unwrap_or_default();
    let tree = s.call("Page.getFrameTree", json!({})).await?;
    look.doc = tree.pointer("/frameTree/frame/loaderId").and_then(Value::as_str).unwrap_or_default().to_owned();
    Ok(look)
}

/// What happened to a check on this read, for the note the bot is given.
pub(crate) struct Outcome {
    pub(crate) now: Wall,
    was: Wall,
    held: bool,
    mark: &'static str,
    waited: Duration,
}

/// Waits out what the page put in front of the bot, as far as the browser may go by itself: an interstitial that
/// clears, a vendor's box that passes on its own, one click on its checkbox, one press on a vendor's held-down control,
/// and a wait for each. Every decision is made on a fresh look: a waiting page may turn into a box while it is waited.
/// A page that cannot be looked at reads as clear, and the bot reads what is there: a failed look does not cost it the
/// page.
pub(crate) async fn wait_out(s: &mut Session) -> Outcome {
    match waited_out(s).await {
        Ok(outcome) => outcome,
        Err(e) => {
            tracing::debug!("a bot check could not be looked at: {e:#}");
            Outcome { now: Wall::Clear, was: Wall::Clear, held: s.wall.held, mark: "generic", waited: s.wall.waited }
        }
    }
}

async fn waited_out(s: &mut Session) -> anyhow::Result<Outcome> {
    let mut look = look_at(s).await?;
    if s.wall.doc != look.doc {
        s.wall = Spent { doc: look.doc.clone(), pointer: s.wall.pointer, ..Spent::default() };
    }
    let was = state(&look);
    // The kind of wall the bot was held up by, as last seen while the page was still one.
    let mut mark = look.mark();
    let mut now = was;
    let done = |now: Wall, mark: &'static str, s: &Session| Outcome { now, was, held: s.wall.held, mark, waited: s.wall.waited };
    if matches!(now, Wall::Clear | Wall::Blocked) {
        return Ok(done(now, mark, s));
    }
    let mut no_box = false;
    let mut tick_box = mark == "tick-box";

    if now == Wall::Checking {
        wait_while(s, Wall::Checking, WAIT, true).await?;
        now = relook(s, &mut look, &mut mark).await?;
        if matches!(now, Wall::Clear | Wall::Blocked) {
            return Ok(done(now, mark, s));
        }
        tick_box = look.mark() == "tick-box";
        // A box drawn in a closed shadow root leaves the page reading as "still waiting" for ever; the browser still
        // knows its frame.
        if now == Wall::Checking && !s.wall.clicked {
            if tick_box_point(s).await?.is_some() {
                tick_box = true;
                mark = "tick-box";
                now = Wall::Check;
            } else {
                no_box = true;
            }
        }
    }
    // A box with a checkbox often passes by itself; a picture puzzle never does.
    if now == Wall::Check && tick_box && !look.puzzle {
        wait_while(s, Wall::Check, SELF_PASS, true).await?;
        now = relook(s, &mut look, &mut mark).await?;
        if matches!(now, Wall::Clear | Wall::Blocked) {
            return Ok(done(now, mark, s));
        }
    }
    // A vendor's control that is held down: no click passes it.
    if now == Wall::Check
        && let Some(at) = look.hold
        && !s.wall.held
    {
        press_and_hold(s, at).await?;
        now = relook(s, &mut look, &mut mark).await?;
        return Ok(done(now, mark, s));
    }
    // One click on a vendor's box, measured just before it, so a page that moved meanwhile is clicked where the box
    // is now. A picture is not clicked, nor a card its vendor passes by holding.
    if matches!(now, Wall::Check | Wall::Checking)
        && !s.wall.clicked
        && !no_box
        && !look.puzzle
        && !look.held_card()
        && let Some(point) = tick_box_point(s).await?
    {
        s.wall.clicked = true;
        let clicked_in = now;
        click(s, point).await?;
        wait_while(s, clicked_in, AFTER_CLICK, false).await?;
        now = relook(s, &mut look, &mut mark).await?;
        if matches!(now, Wall::Clear | Wall::Blocked) {
            return Ok(done(now, mark, s));
        }
    }
    // A click a vendor answered with its held-down control: the other gesture, once.
    if now == Wall::Check
        && let Some(at) = look.hold
        && !s.wall.held
    {
        press_and_hold(s, at).await?;
        now = relook(s, &mut look, &mut mark).await?;
    }
    Ok(done(now, mark, s))
}

/// Looks at the page afresh; the wall's kind follows while the page still is one.
async fn relook(s: &mut Session, look: &mut Look, mark: &mut &'static str) -> anyhow::Result<Wall> {
    *look = look_at(s).await?;
    let now = state(look);
    if now != Wall::Clear {
        *mark = look.mark();
    }
    Ok(now)
}

/// Looks at the page a step at a time until it stops being `from`, or `span` runs out. Within the document's budget,
/// a read that has already spent it does not wait again; a wait that answers a gesture is capped by `span` alone, or a
/// click made after a long wait would be given no time to show whether it passed.
async fn wait_while(s: &mut Session, from: Wall, span: Duration, within_budget: bool) -> anyhow::Result<Wall> {
    let start = Instant::now();
    let mut first = true;
    loop {
        if start.elapsed() >= span || (within_budget && !first && s.wall.waited >= WAIT) {
            return Ok(from);
        }
        first = false;
        s.pump(STEP).await?;
        s.wall.waited += STEP;
        let now = state(&look_at(s).await?);
        if now != from {
            return Ok(now);
        }
    }
}

/// A frame address of the vendor whose card is passed by ticking its box.
fn tick_box_frame(source: &str) -> bool {
    source.contains("challenges.cloudflare.com")
}

/// Where the checkbox sits in a box of the given border: 28 px in from its left edge, halfway down. None for a frame
/// of another shape, which is not the box.
fn checkbox_in(left: f64, top: f64, width: f64, height: f64) -> Option<Point> {
    (width >= 100.0 && (40.0..=120.0).contains(&height)).then_some(Point { x: left + 28.0, y: top + height / 2.0 })
}

/// The frames a vendor's box may be drawn in, nearest first: every frame element of the document, closed shadow roots
/// included, which the page's own script cannot see.
fn tick_box_frames(node: &Value, into: &mut Vec<i64>) {
    if into.len() >= 12 {
        return;
    }
    if node.get("nodeName").and_then(Value::as_str) == Some("IFRAME") {
        let attributes: Vec<&str> = node.get("attributes").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let source = attributes.chunks(2).find(|pair| pair.first() == Some(&"src")).and_then(|pair| pair.get(1)).copied().unwrap_or("");
        if tick_box_frame(source)
            && let Some(id) = node.get("backendNodeId").and_then(Value::as_i64)
        {
            into.push(id);
        }
    }
    for key in ["children", "shadowRoots"] {
        for child in node.get(key).and_then(Value::as_array).into_iter().flatten() {
            tick_box_frames(child, into);
        }
    }
    if let Some(inner) = node.get("contentDocument") {
        tick_box_frames(inner, into);
    }
}

/// Where the checkbox of a vendor's box is on the screen, brought into view first: a box further down the page gives
/// a point the pointer cannot press, and the one click this document is allowed would be spent.
async fn tick_box_point(s: &mut Session) -> anyhow::Result<Option<Point>> {
    let tree = s.call("DOM.getDocument", json!({ "depth": -1, "pierce": true })).await?;
    let mut frames = vec![];
    if let Some(root) = tree.get("root") {
        tick_box_frames(root, &mut frames);
    }
    for id in frames {
        let _ = s.call("DOM.scrollIntoViewIfNeeded", json!({ "backendNodeId": id })).await;
        let Ok(model) = s.call("DOM.getBoxModel", json!({ "backendNodeId": id })).await else { continue };
        let border: Vec<f64> = model.pointer("/model/border").and_then(Value::as_array).map(|b| b.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        if border.len() < 8 {
            continue;
        }
        let xs = border.iter().step_by(2).copied();
        let ys = border.iter().skip(1).step_by(2).copied();
        let (left, right) = xs.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let (top, bottom) = ys.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let Some(point) = checkbox_in(left, top, right - left, bottom - top) else { continue };
        let metrics = s.call("Page.getLayoutMetrics", json!({})).await.unwrap_or_default();
        let width = metrics.pointer("/cssVisualViewport/clientWidth").and_then(Value::as_f64).unwrap_or(1280.0);
        let height = metrics.pointer("/cssVisualViewport/clientHeight").and_then(Value::as_f64).unwrap_or(800.0);
        // A frame that still hangs off the screen leaves a point the pointer cannot press.
        if point.x >= 0.0 && point.y >= 0.0 && point.x < width && point.y < height {
            return Ok(Some(point));
        }
    }
    Ok(None)
}

/// The steps the pointer takes towards `to`: each lands nearer than the one before and none on the straight line from
/// where the pointer was, since a pointer that arrives along one line has plainly been placed there. The sideways
/// wander shrinks as the box is neared, so the press still lands on the box. With nothing moved yet, the hand is taken
/// to come from just beside and below the box.
fn approach(from: Option<Point>, to: Point) -> Vec<Point> {
    let start = from.unwrap_or(Point { x: to.x - 26.0, y: to.y + 30.0 });
    [0.45, 0.2, 0.06]
        .into_iter()
        .map(|left: f64| {
            let wander = 18.0 * left;
            Point {
                x: (start.x + (to.x - start.x) * (1.0 - left) + (rand::random::<f64>() - 0.5) * wander).max(0.0),
                y: (start.y + (to.y - start.y) * (1.0 - left) + (rand::random::<f64>() - 0.5) * wander).max(0.0),
            }
        })
        .collect()
}

async fn mouse(s: &mut Session, kind: &str, at: Point, buttons: u8) -> anyhow::Result<()> {
    let mut params = json!({ "type": kind, "x": at.x, "y": at.y, "buttons": buttons });
    if kind != "mouseMoved"
        && let Some(o) = params.as_object_mut()
    {
        o.insert("button".to_owned(), json!("left"));
        o.insert("clickCount".to_owned(), json!(1));
    }
    s.call("Input.dispatchMouseEvent", params).await.map(|_| ())
}

/// Presses the box the way a hand does: the pointer comes in over a few steps, and the button is held for a moment.
async fn click(s: &mut Session, at: Point) -> anyhow::Result<()> {
    for step in approach(s.wall.pointer, at) {
        mouse(s, "mouseMoved", step, 0).await?;
    }
    mouse(s, "mouseMoved", at, 0).await?;
    s.wall.pointer = Some(at);
    mouse(s, "mousePressed", at, 1).await?;
    // Let go whatever the wait did, or the button stays down for the bot's next steps.
    let pressed = s.pump(Duration::from_millis(rand::random_range(PRESS_MS))).await;
    let released = mouse(s, "mouseReleased", at, 0).await;
    pressed.and(released)
}

/// Presses a vendor's held-down control and keeps it down for the whole cap, unless the page moves first; then gives
/// the page its seconds. The wait decides, not the control: a site may answer a hold with a picture.
async fn press_and_hold(s: &mut Session, at: Point) -> anyhow::Result<()> {
    s.wall.held = true;
    for step in approach(s.wall.pointer, at) {
        mouse(s, "mouseMoved", step, 0).await?;
    }
    mouse(s, "mouseMoved", at, 0).await?;
    s.wall.pointer = Some(at);
    s.pump(Duration::from_millis(60)).await?;
    mouse(s, "mousePressed", at, 1).await?;
    // Let go whatever the hold met, or the button stays down for the bot's next steps.
    let held = hold_down(s).await;
    let released = mouse(s, "mouseReleased", at, 0).await;
    held.and(released)?;
    wait_while(s, Wall::Check, AFTER_HOLD, false).await?;
    Ok(())
}

/// Keeps the pressed control down for the whole cap, unless the page moves first.
async fn hold_down(s: &mut Session) -> anyhow::Result<()> {
    let held = Instant::now();
    while held.elapsed() < HOLD {
        s.pump(HOLD_STEP).await?;
        if state(&look_at(s).await?) != Wall::Check {
            break;
        }
    }
    Ok(())
}

/// What the bot is told about a check on this read, ahead of the page; none when there was none.
pub(crate) fn note(outcome: &Outcome, place: crate::browser::Place) -> Option<String> {
    let person = match place {
        crate::browser::Place::Desktop => {
            "Ask the person to take control of your computer's screen in the app and pass it; your steps on the computer \
             wait while they have it. Go on when they hand it back."
        }
        crate::browser::Place::Engine => {
            "Ask the person to open your browser in the app, from your panel, and pass it on the page; the page is theirs \
             as much as yours, and your next browser step waits while they use it. Go on when they say it passed."
        }
        crate::browser::Place::Here => {
            "Ask the person to open your browser in the app, from your panel, take it and pass it there; your \
             browser steps wait while they hold it. Go on when they give it back."
        }
    };
    let (status, text) = match outcome.now {
        Wall::Clear if outcome.was == Wall::Clear => return None,
        Wall::Clear => ("cleared", "A bot check was in front of the page and passed while the browser waited. Go on from this read; do not reload.".to_owned()),
        Wall::Blocked => (
            "blocked",
            "This site turned the browser away (access denied, or too many requests). Do not retry in a loop or try to get \
             around it: use another source, or tell the person."
                .to_owned(),
        ),
        Wall::Checking => (
            "checking",
            format!(
                "The page is still running a bot check, which may pass by itself. Do not click, reload or try to solve it: \
                 call browser_read, which waits. A read that has used up the waiting does not wait again; if the check \
                 has still not passed, it is the person's step. {person}"
            ),
        ),
        Wall::Check if outcome.held => (
            "check",
            format!("The check is a control that is held down; it was held for a few seconds and did not pass. Do not click it or try again: it is the person's step. {person}"),
        ),
        Wall::Check => (
            "check",
            format!(
                "This page asks whether a person is there (a CAPTCHA, a picture puzzle or a bot check). The browser waited \
                 and, where it was a vendor's box, ticked it once; it did not pass. Do not tick it again, and do not try \
                 to solve it or get around it. {person}"
            ),
        ),
    };
    Some(format!("[bot-check] status={status} mark={} waited={}ms\n{text}", outcome.mark, outcome.waited.as_millis()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(markers: &[&str], text_len: usize) -> Look {
        Look { text_len, markers: markers.iter().map(|m| (*m).to_owned()).collect(), ..Look::default() }
    }

    #[test]
    fn a_box_is_a_check_until_its_token_is_filled_and_only_on_a_short_page() {
        assert_eq!(state(&look(&["tickBox"], 200)), Wall::Check);
        assert_eq!(state(&look(&["tickBox", "tickToken"], 200)), Wall::Clear);
        assert_eq!(state(&look(&["tickBox"], 2500)), Wall::Clear, "a long form with a box at its foot is a page to work with");
        assert_eq!(state(&look(&["puzzleFrameA"], 300)), Wall::Check);
        assert_eq!(state(&look(&["puzzleFrameA", "puzzleTokenA"], 300)), Wall::Clear);
    }

    #[test]
    fn a_waiting_page_is_waited_and_a_refusal_is_told() {
        assert_eq!(state(&look(&["waiting"], 100)), Wall::Checking);
        assert_eq!(state(&Look { waiting_words: true, text_len: 80, ..Look::default() }), Wall::Checking);
        assert_eq!(state(&Look { waiting_words: true, text_len: 5000, ..Look::default() }), Wall::Clear, "words alone count only on a short page");
        assert_eq!(state(&look(&["waiting", "tickBox"], 100)), Wall::Check, "a waiting page with a box is a box");
        assert_eq!(state(&Look { block_page_words: true, ..Look::default() }), Wall::Blocked);
        assert_eq!(state(&Look { blocked_title: true, text_len: 200, ..Look::default() }), Wall::Blocked);
        assert_eq!(state(&Look { status: Some(429), text_len: 100, ..Look::default() }), Wall::Blocked);
        // A check's own page titled as a refusal, or with an incident id, is still a check.
        assert_eq!(state(&Look { blocked_title: true, text_len: 200, markers: vec!["hold".into()], ..Look::default() }), Wall::Check);
        assert_eq!(state(&Look { refused_with_reference: true, text_len: 300, markers: vec!["puzzleDocument".into()], ..Look::default() }), Wall::Check);
        assert_eq!(state(&Look { refused_with_reference: true, text_len: 300, ..Look::default() }), Wall::Blocked);
        assert_eq!(state(&Look { block_page_words: true, markers: vec!["blockPage".into(), "tickBox".into()], ..Look::default() }), Wall::Blocked);
        // A check comes with a 403 too, and is tried before it is called a refusal.
        assert_eq!(state(&Look { status: Some(403), text_len: 100, markers: vec!["tickBox".into()], ..Look::default() }), Wall::Check);
        assert_eq!(state(&look(&[], 100)), Wall::Clear);
    }

    #[test]
    fn a_held_control_is_a_check_and_is_never_clicked() {
        let l = look(&["hold"], 3000);
        assert_eq!(state(&l), Wall::Check);
        assert!(l.held_card() && l.mark() == "hold");
        assert!(!look(&["tickBox"], 100).held_card());
    }

    #[test]
    fn only_a_box_shaped_frame_of_the_vendor_is_clicked_and_at_its_checkbox() {
        assert_eq!(checkbox_in(100.0, 200.0, 300.0, 65.0), Some(Point { x: 128.0, y: 232.5 }));
        assert_eq!(checkbox_in(10.0, 10.0, 400.0, 500.0), None, "a whole-page frame is no box");
        assert_eq!(checkbox_in(0.0, 0.0, 0.0, 0.0), None, "an invisible widget is not clicked");
        assert!(tick_box_frame("https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/b/turnstile/if/ov2"));
        assert!(!tick_box_frame("https://www.google.com/recaptcha/api2/anchor?k=x"));
    }

    #[test]
    fn frames_are_found_in_closed_shadow_roots_too() {
        let tree = json!({ "nodeName": "#document", "children": [{ "nodeName": "DIV", "shadowRoots": [{ "nodeName": "#document-fragment", "children": [
            { "nodeName": "IFRAME", "backendNodeId": 7, "attributes": ["src", "https://challenges.cloudflare.com/x"] },
            { "nodeName": "IFRAME", "backendNodeId": 8, "attributes": ["src", "https://ads.example/x"] }
        ] }] }] });
        let mut found = vec![];
        tick_box_frames(&tree, &mut found);
        assert_eq!(found, vec![7]);
    }

    #[test]
    fn the_pointer_comes_in_steps_that_end_near_the_box() {
        let to = Point { x: 200.0, y: 100.0 };
        let steps = approach(Some(Point { x: 0.0, y: 0.0 }), to);
        assert_eq!(steps.len(), 3);
        let far = |p: &Point| ((p.x - to.x).powi(2) + (p.y - to.y).powi(2)).sqrt();
        assert!(steps.windows(2).all(|w| far(&w[1]) < far(&w[0])), "{steps:?}");
        assert!(far(&steps[2]) < 15.0, "{steps:?}");
    }

    #[test]
    fn the_note_names_the_state_and_hands_a_check_to_the_person() {
        let o = |now, was, held| Outcome { now, was, held, mark: "tick-box", waited: Duration::from_secs(3) };
        use crate::browser::Place;
        assert_eq!(note(&o(Wall::Clear, Wall::Clear, false), Place::Desktop), None);
        assert!(note(&o(Wall::Clear, Wall::Check, false), Place::Desktop).unwrap().starts_with("[bot-check] status=cleared mark=tick-box waited=3000ms"));
        let check = note(&o(Wall::Check, Wall::Check, false), Place::Desktop).unwrap();
        assert!(check.contains("take control") && check.contains("do not try to solve it"), "{check}");
        assert!(!note(&o(Wall::Check, Wall::Check, false), Place::Here).unwrap().contains("take control"));
        let shared = note(&o(Wall::Check, Wall::Check, false), Place::Engine).unwrap();
        assert!(shared.contains("pass it on the page") && !shared.contains("take it"), "{shared}");
        assert!(note(&o(Wall::Check, Wall::Check, true), Place::Desktop).unwrap().contains("held down"));
        assert!(note(&o(Wall::Blocked, Wall::Blocked, false), Place::Desktop).unwrap().contains("turned the browser away"));
    }
}
