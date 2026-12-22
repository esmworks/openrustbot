//! The script that reads a page as a person sees it: its words, and what can be pressed or typed into, numbered. Kept
//! apart from the browser's own running, since what counts as seen is a matter of its own.

/// The page reader for one document, numbering at most `max` elements, new ones from `base` on.
pub(crate) fn reader(base: u64, max: usize) -> String {
    READ.replace("MAX", &max.to_string()).replace("CARD_FIELD_JS", crate::browser::CARD_FIELD).replace("OPENED_JS", crate::browser_layers::OPENED).replace("BASE", &base.to_string())
}

/// Numbers what can be clicked or typed into and gives the title, address and visible text with them as JSON. The
/// numbers are kept in the server's own world (`globalThis.orbNumbered`), not marked on the elements, where the page
/// would see them, until the next read.
const READ: &str = r#"(() => {
  const numbered = globalThis.orbNumbered = [];
  const clean = (t, max = 120) => (t || '').replace(/\s+/g, ' ').trim().slice(0, max);
  // Whether an element is kept from screen readers, itself or by what is around it, up to a dialog open on the screen.
  const keptOf = new Map(), opened = OPENED_JS;
  const kept = e => {
    if (!e || e === document.documentElement || e === document.body) return false;
    if (!keptOf.has(e)) keptOf.set(e, !opened(e) && (e.getAttribute('aria-hidden') === 'true' || kept(e.parentElement || (e.getRootNode && e.getRootNode().host) || null)));
    return keptOf.get(e);
  };
  // Whether an element is out of sight for a person: itself or an element around it is hidden, inert, see-through,
  // clipped away or shrunk to a point. Asked once per element.
  const hiddenOf = new Map();
  const gone = e => {
    if (!e || e === document.documentElement || e === document.body) return false;
    if (hiddenOf.has(e)) return hiddenOf.get(e);
    let h = e.hidden || e.inert || ['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE'].includes(e.tagName);
    if (!h) { const s = getComputedStyle(e); h = s.display === 'none' || s.visibility === 'hidden' || s.visibility === 'collapse' || s.opacity === '0' || s.contentVisibility === 'hidden' || /^inset\((50|100)%\)$/.test(s.clipPath) || (s.position === 'absolute' || s.position === 'fixed') && /^rect\(0px,? 0px,? 0px,? 0px\)$/.test(s.clip) || s.display !== 'contents' && s.overflow !== 'visible' && (r => r.width <= 1 && r.height <= 1)(e.getBoundingClientRect()); }
    h = h || gone(e.parentElement || (e.getRootNode && e.getRootNode().host) || null);
    hiddenOf.set(e, h);
    return h;
  };
  const hidden = e => gone(e) || kept(e);
  const shown = e => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !hidden(e); };
  const selector = 'a[href], button, input:not([type=hidden]), select, textarea, summary, [role=button], [role=link], [role=checkbox], [role=radio], [role=switch], [role=tab], [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=option], [role=treeitem], [role=combobox], [role=textbox], [role=searchbox], [role=slider], [role=spinbutton], [contenteditable=""], [contenteditable=true]';
  const named = e => {
    const by = (e.getAttribute('aria-labelledby') || '').split(/\s+/).map(id => id && document.getElementById(id)).filter(Boolean);
    if (by.length) return clean(by.map(l => l.innerText || l.textContent).join(' '));
    const title = e.querySelector && e.querySelector('svg title');
    return title ? clean(title.textContent) : '';
  };
  // Parts of a page drawn inside components (open shadow roots) are read as the page shows them.
  const roots = [document];
  for (let i = 0; i < roots.length && roots.length < 500; i++) for (const e of roots[i].querySelectorAll('*')) if (e.shadowRoot) roots.push(e.shadowRoot);
  // An element keeps its number while it stays on the page; one new to the page takes a number never given before.
  const ids = globalThis.orbIds = globalThis.orbIds || new WeakMap();
  // On a page with more than MAX, the ones nearest the part in view are numbered, so scrolling brings others.
  let found = roots.flatMap(r => [...r.querySelectorAll(selector)]).filter(shown), away = [];
  if (found.length > MAX) {
    const far = e => { const r = e.getBoundingClientRect(); return r.bottom < 0 ? -r.bottom : r.top > innerHeight ? r.top - innerHeight : 0; };
    const near = new Set(found.map(e => [e, far(e)]).sort((a, b) => a[1] - b[1]).slice(0, MAX).map(p => p[0]));
    [away, found] = [found.filter(e => !near.has(e) && ids.has(e)).map(e => ids.get(e)), found.filter(e => near.has(e))];
  }
  let next = BASE;
  const elements = [];
  for (const e of found) {
    const tag = e.tagName.toLowerCase();
    const type = tag === 'input' ? (e.type || 'text') : '';
    const labelled = e.labels && e.labels[0] ? clean(e.labels[0].innerText) : '';
    const image = e.querySelector && e.querySelector('img[alt]');
    const textual = ['button', 'submit', 'reset'].includes(type);
    const label = clean(e.getAttribute('aria-label')) || named(e) || labelled || (tag === 'input' || tag === 'textarea' || tag === 'select' ? '' : clean(e.innerText)) || (textual ? clean(e.value) : '') || clean(e.title) || (image ? clean(image.alt) : '');
    let n = ids.get(e);
    if (!n) { n = next++; ids.set(e, n); }
    const item = { n, tag, type, label };
    const role = e.getAttribute('role');
    if (role) item.role = clean(role, 30);
    const states = [];
    for (const [attr, yes, no] of [['aria-expanded', 'expanded', 'collapsed'], ['aria-pressed', 'pressed', ''], ['aria-selected', 'selected', ''], ['aria-checked', 'checked', 'unchecked']]) {
      const v = e.getAttribute(attr);
      if (v === 'true' && yes) states.push(yes);
      else if (v === 'false' && no) states.push(no);
      else if (v === 'mixed') states.push('partly checked');
    }
    if (e.getAttribute('aria-disabled') === 'true') states.push('disabled');
    if (e.required || e.getAttribute('aria-required') === 'true') states.push('required');
    if ((e.readOnly && (tag === 'input' || tag === 'textarea')) || e.getAttribute('aria-readonly') === 'true') states.push('read-only');
    if (e === document.activeElement) states.push('focused');
    if (states.length) item.states = states;
    if (e.placeholder) item.placeholder = clean(e.placeholder);
    if (tag === 'input' && !textual && type !== 'password' && type !== 'checkbox' && type !== 'radio' && e.value) item.value = CARD_FIELD_JS(e) ? '••••••' : clean(e.value, 200);
    if (tag === 'textarea' && e.value) item.value = clean(e.value, 200);
    if (type === 'checkbox' || type === 'radio') item.checked = e.checked;
    if (tag === 'a') item.href = e.href;
    if (tag === 'select') { item.options = [...e.options].slice(0, 30).map(o => clean(o.text, 60)); item.selected = e.selectedIndex >= 0 ? clean(e.options[e.selectedIndex].text, 60) : ''; }
    if (e.disabled) item.disabled = true;
    numbered[item.n] = e;
    elements.push(item);
  }
  // The words a person can see: text hidden, inert, see-through, of no size or where no scroll of the page brings
  // it is left out, so a page cannot slip the bot words the person never sees. A new line starts where a block does.
  const blockOf = new Map();
  const block = e => {
    let at = e;
    while (at && at !== document.body) {
      if (!blockOf.has(at)) { const d = getComputedStyle(at).display; blockOf.set(at, !d.startsWith('inline') && d !== 'contents'); }
      if (blockOf.get(at)) return at;
      at = at.parentElement || (at.getRootNode && at.getRootNode().host) || null;
    }
    return document.body;
  };
  // The text nodes in the order the page draws them: a component's shadow tree in place of its children, and what a
  // slot shows in place of the slot.
  function* drawn(node) {
    if (node.nodeType === Node.TEXT_NODE) { yield node; return; }
    if (node.nodeType !== Node.ELEMENT_NODE && node.nodeType !== Node.DOCUMENT_FRAGMENT_NODE) return;
    const kids = node.shadowRoot ? node.shadowRoot.childNodes : node.localName === 'slot' && node.assignedNodes({ flatten: true }).length ? node.assignedNodes({ flatten: true }) : node.childNodes;
    for (const kid of kids) yield* drawn(kid);
  }
  const lines = [];
  let line = '', last = null, count = 0;
  if (document.body) {
    const walker = drawn(document.body);
    const range = document.createRange();
    for (let node = walker.next().value; node && count < 40000; node = walker.next().value, count++) {
      const words = node.data.replace(/\s+/g, ' ');
      if (!words.trim() || hidden(node.parentElement)) continue;
      range.selectNodeContents(node);
      if (![...range.getClientRects()].some(r => r.width > 0 && r.height > 0 && r.right + scrollX > 0 && r.bottom + scrollY > 0)) continue;
      const b = block(node.parentElement);
      if (b !== last || node.parentElement.tagName === 'BR') { if (line.trim()) lines.push(line.trim()); line = ''; last = b; }
      line += words;
    }
  }
  if (line.trim()) lines.push(line.trim());
  const text = lines.join('\n');
  return JSON.stringify({ title: document.title, url: location.href, text, elements, away, next });
})()"#;
