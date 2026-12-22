//! The boxes shown over a page that a person would deal with before going on: a chat box, a cookie or sign-up notice,
//! an opened dialog. A read lists the page's text and elements in the page's own order, where such a box usually comes
//! last, and nothing in it says the box covers the rest: the bot read on and clicked under it while the person
//! watching saw the box stay, and the clicks went to the box. So a read names each box first, with its words and the
//! numbers of its elements, and says what a person would do with it.

use crate::browser::Session;
use serde_json::Value;

/// The most boxes named: more than that is the page's own frame rather than something in the way.
const MOST: usize = 3;
/// How much of a box's words are given: enough to tell what it is.
const WORDS: usize = 200;

/// Whether an element is an opened dialog a person sees now: it is in the window, and the page's own hit-testing finds
/// it on top at one of a few points. Some sites mark such a dialog, or what holds it, as kept from screen readers
/// (`aria-hidden`) while it is on the screen, so what is in it is read and pressed all the same. One under another box
/// is not, as a page rightly marks it.
pub(crate) const OPENED: &str = r#"(e => {
  const open = e.tagName === 'DIALOG' && e.hasAttribute('open') || ['dialog', 'alertdialog'].includes((e.getAttribute('role') || '').toLowerCase()) || e.getAttribute('aria-modal') === 'true';
  if (!open) return false;
  const r = e.getBoundingClientRect();
  const [l, t, w, h] = [Math.max(r.left, 0), Math.max(r.top, 0), Math.min(r.right, innerWidth) - Math.max(r.left, 0), Math.min(r.bottom, innerHeight) - Math.max(r.top, 0)];
  if (w <= 1 || h <= 1) return false;
  return [[0.5, 0.5], [0.2, 0.2], [0.8, 0.2], [0.2, 0.8], [0.8, 0.8]].some(([x, y]) => {
    let hit = document.elementFromPoint(l + x * w, t + y * h);
    while (hit && hit.shadowRoot) { const inner = hit.shadowRoot.elementFromPoint(l + x * w, t + y * h); if (!inner || inner === hit) break; hit = inner; }
    for (; hit; hit = hit.parentElement || (hit.getRootNode && hit.getRootNode().host) || null) if (hit === e) return true;
    return false;
  });
})"#;

/// Whether an element is kept from screen readers by itself or by something around it, up to an [`OPENED`] dialog.
pub(crate) fn kept_back() -> String {
    format!(
        "(e => {{ const opened = {OPENED}; for (let c = e; c; c = c.parentElement || (c.getRootNode && c.getRootNode().host) || null) {{ if (opened(c)) return false; if (c.getAttribute('aria-hidden') === 'true') return true; }} return false; }})"
    )
}

/// The note on the boxes over the page, empty when there are none. Run after the page is read, so that the numbers it
/// gives are that read's. A page that cannot be looked at gives none rather than holding the read.
pub(crate) async fn note(s: &mut Session) -> String {
    let found = s.eval(&FIND.replace("MOST", &MOST.to_string()).replace("WORDS", &WORDS.to_string())).await.unwrap_or_default();
    let boxes: Vec<Value> = serde_json::from_str(&found).unwrap_or_default();
    if boxes.is_empty() {
        return String::new();
    }
    let mut out = String::from("Over the page now (the person sees it, and it covers what is under it):");
    for b in &boxes {
        out.push_str(&format!("\n- {}", b["what"].as_str().unwrap_or("a box")));
        if let Some(words) = b["words"].as_str().filter(|w| !w.is_empty()) {
            out.push_str(&format!(": {words}"));
        }
        let numbers: Vec<String> = b["numbers"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|n| format!("[{n}]")).collect();
        if !numbers.is_empty() {
            out.push_str(&format!(" (its elements {})", numbers.join(" ")));
        }
    }
    out.push_str(
        "\nA notice in your way (cookies, a newsletter or sign-up, an ad, an app offer, a chat box you do not need) you \
         close first, as a person would: its close button, Escape, or the choice it asks; for cookies, refuse or keep \
         only the necessary ones. One your own step opened (a form, a question) you work in. A fixed part of the site \
         (a cart bar) you leave as it is.",
    );
    out
}

/// Run in the page after a read: the boxes over it, at most MOST. A box is the outermost fixed layer, or dialog, at
/// points across the screen that has something to press and is big enough to be in the way. A page's own header, menu
/// or sidebar is not one: a bar across the top or a column down one side is there on every page with nothing to close.
/// Nor is a fixed layer over the whole screen that holds the page's own parts (its main part, navigation or header):
/// that is the page itself, which an app draws in a fixed root, and a box over the page is looked for inside it.
const FIND: &str = r#"(() => {
  const W = innerWidth, H = innerHeight;
  const up = e => e.parentElement || (e.getRootNode && e.getRootNode().host) || null;
  const dialog = e => (e.tagName === 'DIALOG' && e.hasAttribute('open')) || ['dialog', 'alertdialog'].includes((e.getAttribute('role') || '').toLowerCase()) || e.getAttribute('aria-modal') === 'true';
  const within = (outer, inner) => { for (let c = inner; c; c = up(c)) if (c === outer) return true; return false; };
  const page = e => {
    if (dialog(e)) return false;
    const r = e.getBoundingClientRect();
    return r.width * r.height >= 0.9 * W * H && !!e.querySelector('main, [role=main], nav, [role=navigation], header, [role=banner]');
  };
  const found = [];
  for (const fx of [0.1, 0.3, 0.5, 0.7, 0.9]) for (const fy of [0.1, 0.3, 0.5, 0.7, 0.9, 0.98]) {
    if (found.length === MOST) break;
    let hit = document.elementFromPoint(fx * W, fy * H);
    while (hit && hit.shadowRoot) { const inner = hit.shadowRoot.elementFromPoint(fx * W, fy * H); if (!inner || inner === hit) break; hit = inner; }
    let layer = null;
    for (let c = hit; c; c = up(c)) {
      if (c === document.body || c === document.documentElement) break;
      if ((dialog(c) || getComputedStyle(c).position === 'fixed') && !page(c)) layer = c;
    }
    if (!layer || found.some(f => within(f, layer) || within(layer, f))) continue;
    const role = (layer.getAttribute('role') || '').toLowerCase();
    const menu = ['HEADER', 'NAV'].includes(layer.tagName) || ['banner', 'navigation', 'menubar'].includes(role) || !!layer.querySelector('nav, [role=navigation]');
    const links = layer.querySelectorAll('a[href]').length;
    const presses = layer.querySelectorAll('button, [role=button], input, select, iframe').length;
    const box = layer.getBoundingClientRect();
    const big = box.width * box.height >= 0.02 * W * H;
    const frame = !dialog(layer) && ((box.top <= 1 && box.width >= 0.9 * W && box.height < 0.25 * H) || ((box.left <= 1 || box.right >= W - 1) && box.height >= 0.8 * H && box.width < 0.35 * W));
    if (menu || frame || !big || presses + links === 0 || (!dialog(layer) && links >= 4 && links >= 2 * presses)) continue;
    found.push(layer);
  }
  const numbered = globalThis.orbNumbered || [];
  return JSON.stringify(found.map(layer => {
    const label = (layer.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
    const numbers = [];
    numbered.forEach((e, n) => { if (e && within(layer, e) && numbers.length < 20) numbers.push(n); });
    return {
      what: (dialog(layer) ? 'dialog' : 'box') + (label ? ' "' + label + '"' : ''),
      words: (layer.innerText || '').replace(/\s+/g, ' ').trim().slice(0, WORDS),
      numbers,
    };
  }));
})()"#;
