//! Pressing an element of the page as a person's mouse would, and knowing that the press reached it. A press goes to
//! whatever is on top at its point: a chat box, a banner or a menu the page opened over the element takes it, the
//! element is not pressed, and nothing tells the bot so; it would go on as though it had clicked. So the press is
//! aimed at a point of the element nothing covers, and the page is watched while it lands: one that reaches something
//! else is stopped there, so that nothing is pressed by mistake, and is tried again, and the bot is told what is in
//! the way when it does not get through.

use crate::browser::{Session, gone, script};
use anyhow::bail;
use serde_json::{Value, json};

/// How many times a press that something else took is aimed and tried again: a page that moves its element away from
/// an approaching pointer, or shows something over it for a moment, has settled by then.
const TRIES: usize = 3;

/// Brings element `n` into view, waits until it stops moving (a page scrolling smoothly, a box still opening) and
/// gives a point of it where a press lands on the element itself: its middle, or else an inner corner, as a person
/// would press beside a thin strip or an arrow laid over the middle. None for an element drawn without a size, or one
/// a press would pass through to what holds it, which is pressed by its script instead. A link is kept to this tab.
/// Fails, naming it, when something else covers every such point.
pub(crate) async fn aim(s: &mut Session, n: u64) -> anyhow::Result<Option<(f64, f64)>> {
    let found = s.eval_at(n, &script(&AIM.replace("find(N)", &format!("find({n})")))).await?;
    if found == "gone" || found.is_empty() {
        bail!("{}", gone(n));
    }
    let at: Value = serde_json::from_str(&found)?;
    if let Some(cover) = at.get("cover").and_then(Value::as_str) {
        bail!("{}", covered(n, cover));
    }
    // An element inside a frame is pressed at its place in the tab's window, as it is now.
    let coordinate = |key: &str| at.get(key).and_then(Value::as_f64);
    match coordinate("x").zip(coordinate("y")) {
        Some(point) => Ok(Some(crate::browser_frames::to_window(s, n, point).await?)),
        None => Ok(None),
    }
}

/// Presses element `n` at `at`, where [`aim`] found it. A press that reached something else did nothing; it is aimed
/// and tried again, and fails, saying what took it, when it does not get through.
/// How a click presses: which button, how many times, with which keys held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct How {
    pub button: &'static str,
    pub count: u8,
    /// The keys held, as the browser counts them: Alt 1, Ctrl 2, Meta 4, Shift 8.
    pub modifiers: i64,
}

impl Default for How {
    fn default() -> Self {
        How { button: "left", count: 1, modifiers: 0 }
    }
}

impl How {
    /// The click a tool call asks for: `button` (left, right, middle), `double`, and `keys` held (shift, ctrl,
    /// alt, meta).
    pub(crate) fn of(args: &serde_json::Value) -> anyhow::Result<How> {
        let button = match args.get("button").and_then(serde_json::Value::as_str).unwrap_or("left") {
            "left" => "left",
            "right" => "right",
            "middle" => "middle",
            other => bail!("There is no {other:?} button; use left, right or middle."),
        };
        let count = if args.get("double").and_then(serde_json::Value::as_bool) == Some(true) { 2 } else { 1 };
        let mut modifiers = 0;
        for key in args.get("keys").and_then(serde_json::Value::as_array).into_iter().flatten() {
            modifiers |= match key.as_str().unwrap_or("").to_lowercase().as_str() {
                "alt" | "option" => 1,
                "ctrl" | "control" => 2,
                "meta" | "cmd" | "command" => 4,
                "shift" => 8,
                other => bail!("There is no {other:?} key to hold; use shift, ctrl, alt or meta."),
            };
        }
        Ok(How { button, count, modifiers })
    }

    fn plain(&self) -> bool {
        *self == How::default()
    }
}

pub(crate) async fn click(s: &mut Session, n: u64, at: Option<(f64, f64)>, how: How) -> anyhow::Result<()> {
    let mut at = at;
    let mut took = String::new();
    for attempt in 0..TRIES {
        if attempt > 0 {
            at = aim(s, n).await?;
        }
        let Some((x, y)) = at else {
            // Drawn without a size: only a plain click can be given, from the page's side.
            anyhow::ensure!(how.plain(), "Element {n} has no size on the page, so it can only be clicked plainly.");
            s.eval_at(n, &script(&format!("const e = find({n}); if (e) e.click();"))).await?;
            return Ok(());
        };
        let watching = s.eval_at(n, &script(&WATCH.replace("find(N)", &format!("find({n})")).replace("+ N +", &format!("+ {n} +")))).await?;
        if watching == "gone" {
            bail!("{}", gone(n));
        }
        let pressed = press(s, x, y, how).await;
        // The press may have taken the page elsewhere, with what watched it: a page left was reached.
        // Asked where the watching was put: an element in a frame was watched in the frame's document.
        let missed = s.eval_at(n, "globalThis.orbPressed ? globalThis.orbPressed() : ''").await.unwrap_or_default();
        pressed?;
        if missed.is_empty() {
            return Ok(());
        }
        took = missed;
    }
    bail!("Nothing was clicked: each press on element {n} went to {took} instead, which the page put over it. Call browser_read and close or move what is in the way first.")
}

/// Presses the point `at` of the last screenshot, for what has no element to number (a map, a chart, a canvas). The
/// picture has the screen's pixels, the press the page's, which differ on a screen that draws more than one pixel to
/// each of the page's.
pub(crate) async fn at_point(s: &mut Session, at: (f64, f64), how: How) -> anyhow::Result<()> {
    let ratio = s.eval("String(devicePixelRatio || 1)").await?.parse::<f64>().ok().filter(|r| *r > 0.0).unwrap_or(1.0);
    let size = s.eval("JSON.stringify([innerWidth, innerHeight])").await?;
    let (x, y) = (at.0 / ratio, at.1 / ratio);
    if let Ok([w, h]) = serde_json::from_str::<[f64; 2]>(&size)
        && (x > w || y > h)
    {
        bail!("The point {}, {} is outside the page as the screenshot shows it ({} by {} pixels).", at.0, at.1, (w * ratio).round(), (h * ratio).round());
    }
    s.quiet().await?;
    press(s, x, y, how).await
}

async fn press(s: &mut Session, x: f64, y: f64, how: How) -> anyhow::Result<()> {
    let m = how.modifiers;
    if let Some(glide) = s.point(x, y, false) {
        tokio::time::sleep(glide).await;
    }
    s.call("Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y, "modifiers": m })).await?;
    // A double click is two clicks, the second counted as the second, as a person's is.
    for count in 1..=how.count {
        let at = |kind: &str| json!({ "type": kind, "x": x, "y": y, "button": how.button, "clickCount": count, "modifiers": m });
        s.call("Input.dispatchMouseEvent", at("mousePressed")).await?;
        s.call("Input.dispatchMouseEvent", at("mouseReleased")).await?;
        s.point(x, y, true);
    }
    Ok(())
}

pub(crate) fn covered(n: u64, cover: &str) -> String {
    format!(
        "Nothing was clicked: element {n} is covered by {cover}, which would get the click. Close or move what covers \
         it (a chat box, a banner, a menu), or scroll, then call browser_read for the current numbers."
    )
}

/// Run in the page with `find` at hand (see `script`): the element's point, `{ cover }` naming what lies over it, or
/// `{}` for a press by its script. What it names is the outermost layer over the element, with its words, as the bot
/// would find it in a read: the chat box rather than the line of text in it that was hit.
const AIM: &str = r#"const e = find(N); if (!e) return 'gone';
e.scrollIntoView({ block: 'center', inline: 'center' });
if (e.tagName === 'A') e.removeAttribute('target');
const frame = () => new Promise(done => { requestAnimationFrame(() => done()); setTimeout(done, 50); });
const box = () => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; };
return (async () => {
  let last = box();
  for (let i = 0; i < 30; i++) {
    await frame();
    const now = box();
    const still = now.every((v, j) => Math.abs(v - last[j]) < 0.5);
    last = now;
    if (still) break;
  }
  if (!e.isConnected) return 'gone';
  const [left, top, width, height] = last;
  const l = Math.max(left, 0), t = Math.max(top, 0), r = Math.min(left + width, innerWidth), b = Math.min(top + height, innerHeight);
  if (width === 0 || height === 0 || r <= l || b <= t) return '{}';
  const dx = Math.min(4, (r - l) / 4), dy = Math.min(4, (b - t) / 4);
  const points = [[(l + r) / 2, (t + b) / 2], [l + dx, t + dy], [r - dx, t + dy], [l + dx, b - dy], [r - dx, b - dy]];
  const reaches = hit => {
    for (let x = hit; x; x = x.parentNode || x.host) if (x === e) return true;
    return [...(e.labels || [])].some(label => label.contains(hit));
  };
  let cover = null, holder = false;
  for (const [x, y] of points) {
    let hit = document.elementFromPoint(x, y);
    while (hit && hit.shadowRoot) { const inner = hit.shadowRoot.elementFromPoint(x, y); if (!inner || inner === hit) break; hit = inner; }
    if (!hit) continue;
    if (reaches(hit)) return JSON.stringify({ x, y });
    if (hit.contains(e)) holder = true; else cover = cover || hit;
  }
  if (holder || !cover) return '{}';
  let outer = cover;
  while (outer.parentElement && !outer.parentElement.contains(e)) outer = outer.parentElement;
  const words = (outer.getAttribute('aria-label') || outer.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 80);
  return JSON.stringify({ cover: outer.tagName.toLowerCase() + (words ? ' "' + words + '"' : '') });
})();"#;

/// Run in the page with `find` at hand, just before a press: watches the press land. The first event of it tells
/// whether it reached the element (or the element's label); an element the page took away before the press is not
/// reached, as what came in its place got the press. One that reached something else is stopped there and
/// then, with the rest of the press, so that it does nothing. `orbPressed()` stops watching and names what took it,
/// empty when nothing did. The watching is in the server's own world, so the page never sees it.
const WATCH: &str = r#"const e = find(N); if (!e) return 'gone';
if (globalThis.orbPressed) globalThis.orbPressed();
const kinds = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'auxclick', 'dblclick', 'contextmenu'];
let looked = false, missed = '';
const name = x => {
  if (!x || !x.tagName) return 'another part of the page';
  let outer = x;
  while (outer.parentElement && !outer.parentElement.contains(e)) outer = outer.parentElement;
  const words = (outer.getAttribute('aria-label') || outer.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 80);
  return outer.tagName.toLowerCase() + (words ? ' "' + words + '"' : '');
};
const watch = event => {
  if (!event.isTrusted) return;
  if (!looked) {
    looked = true;
    const path = event.composedPath();
    const reached = e.isConnected && (path.includes(e) || path.some(x => x && x.localName === 'label' && x.control === e));
    if (!reached) missed = e.isConnected ? name(path[0]) : name(path[0]) + ', which the page put where element ' + N + ' was';
  }
  if (missed) { event.preventDefault(); event.stopImmediatePropagation(); }
};
for (const kind of kinds) addEventListener(kind, watch, true);
globalThis.orbPressed = () => { for (const kind of kinds) removeEventListener(kind, watch, true); globalThis.orbPressed = null; return missed; };
return 'watching';"#;
