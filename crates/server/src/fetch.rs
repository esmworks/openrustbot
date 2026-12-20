//! What a routine reads without a bot: an address's text for a fetch step and a watched page, and the named values
//! an extract step takes out of JSON.
//!
//! Requests go through [`Outbound`]: only the server's owner reaches private addresses, and every hop of a redirect
//! is checked again, as the client itself follows none. Only text is read, and only so much of it.

use std::collections::HashMap;

use protocol::RoutineInput;

use crate::App;
use crate::outbound::{self, Outbound};

/// The most bytes of a body read.
const BODY_MAX: usize = 2_000_000;
/// The most characters of text given on.
pub const TEXT_MAX: usize = 50_000;
/// The most redirects followed.
const HOPS: usize = 5;

/// The text at `url`, read for `owner`; a page's words without its markup. Gives why there is none.
pub async fn read(app: &App, owner: &str, url: &str) -> Result<String, String> {
    let (kind, text, _) = read_raw(app, owner, url, BODY_MAX).await?;
    let html = kind.contains("html") || (kind.is_empty() && text.trim_start().starts_with('<'));
    let text = if html { page_text(&text) } else { without_unseen(&text) };
    Ok(text.chars().take(TEXT_MAX).collect())
}

/// The body at `url` as it came, at most `max` bytes, with its content type in lower case and the address it came from
/// after any redirect; text only, through the same guards as [`read`].
pub async fn read_raw(app: &App, owner: &str, url: &str, max: usize) -> Result<(String, String, String), String> {
    let private = crate::connections::private_allowed(app, owner);
    let client = app.connections.outbound.client(private);
    let mut url = reqwest::Url::parse(url.trim()).map_err(|_| "The address is not one that can be read.".to_owned())?;
    for _ in 0..=HOPS {
        Outbound::check(&url, private).map_err(|why| format!("The address cannot be read: {why}."))?;
        let mut resp = client.get(url.clone()).send().await.map_err(outbound::why)?;
        let status = resp.status();
        if status.is_redirection() {
            let to = resp.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).ok_or("The address sent the request on without saying where.")?;
            url = url.join(to).map_err(|_| "The address sent the request on to an address that cannot be read.".to_owned())?;
            continue;
        }
        if !status.is_success() {
            return Err(format!("The address answered {}.", status.as_u16()));
        }
        let kind = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        if !(kind.is_empty() || kind.starts_with("text/") || kind.contains("json") || kind.contains("xml")) {
            return Err(format!("The address gave {kind}, not text."));
        }
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(outbound::why)? {
            body.extend_from_slice(&chunk);
            if body.len() >= max {
                body.truncate(max);
                break;
            }
        }
        return Ok((kind, String::from_utf8_lossy(&body).into_owned(), url.to_string()));
    }
    Err("The address sent the request on too many times.".to_owned())
}

/// `text` without the characters that show as nothing (see `engine::unseen`), so a page cannot hide words for a bot
/// to read and the person not to.
pub fn without_unseen(text: &str) -> String {
    engine::unseen::clean(text).into_owned()
}

/// The elements that have no closing tag, so one marked hidden hides nothing after it.
const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// An opening tag's attributes, in lower case: each name with its value, quoted or not, or an empty one.
fn attributes(tag: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    // The element's name ends at a space or a slash: a browser reads `<div/hidden>` as a div with `hidden`.
    let mut rest = tag.find(|c: char| c.is_whitespace() || c == '/').map_or("", |at| &tag[at..]);
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        // An `=` where a name should start is taken as its first letter, and what follows is read on, as a browser does.
        let first = usize::from(rest.starts_with('='));
        let name_end = rest[first..].find(|c: char| c.is_whitespace() || matches!(c, '=' | '/' | '>')).map_or(rest.len(), |n| n + first);
        if name_end == 0 {
            return out;
        }
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            out.push((name, ""));
            continue;
        };
        let after = after.trim_start();
        let (value, next) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let body = &after[1..];
                body.find(q).map_or((body, ""), |end| (&body[..end], &body[end + 1..]))
            }
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        out.push((name, value));
        rest = next;
    }
}

/// Whether an opening tag, in lower case, hides what it holds by itself: the `hidden` attribute, or an inline style
/// that shows nothing (no display, hidden, no size, no opacity, or put far off the page). A class or a stylesheet
/// that hides is not seen here, nor a page's `html` or `body`, which a script often shows once it has loaded.
fn hides(name: &str, tag: &str) -> bool {
    if matches!(name, "html" | "body") {
        return false;
    }
    let attrs = attributes(tag);
    let style: String = attrs.iter().filter(|(n, _)| *n == "style").flat_map(|(_, v)| v.chars()).filter(|c| !c.is_whitespace()).collect();
    let zero = |prop: &str| style.match_indices(prop).any(|(at, _)| {
        let number: String = style[at + prop.len()..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        number.parse::<f64>().is_ok_and(|n| n == 0.0)
    });
    let far = ["left:-", "top:-", "text-indent:-", "margin-left:-"]
        .iter()
        .any(|prop| style.match_indices(prop).any(|(at, _)| style[at + prop.len()..].chars().take_while(char::is_ascii_digit).count() >= 4));
    attrs.iter().any(|(n, _)| *n == "hidden") || style.contains("display:none") || style.contains("visibility:hidden") || zero("font-size:") || zero("opacity:") || far
}

/// A hidden element being read past: what was written before it, its name, and the elements opened inside it since,
/// so its end is found as a browser finds it.
struct Hiding {
    kept: usize,
    name: String,
    inside: Open,
}

/// Elements a browser closes at the next of their kind beside them, without an end tag.
const ENDS_AT_NEXT: &[&str] = &["p", "li", "dt", "dd", "tr", "td", "th", "option"];
/// The blocks whose start closes a paragraph left open, as a browser reads it.
const ENDS_A_P: &[&str] = &[
    "address", "article", "aside", "blockquote", "dd", "details", "dialog", "div", "dl", "dt", "fieldset", "figcaption", "figure", "footer", "form", "h1",
    "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "li", "main", "menu", "nav", "ol", "p", "pre", "section", "table", "ul",
];

/// Whether `name` is a block a browser does not let the end tag of an element around it reach past (`<span><div>`
/// leaves `</span>` passed over), unless that end tag is of a block too and the two are in the same scope.
fn block(name: &str) -> bool {
    ENDS_A_P.contains(&name)
        || matches!(name, "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "caption" | "center" | "summary" | "button" | "select" | "textarea" | "object" | "marquee")
}

/// The elements that the end tag of the block `name` does not reach past: what holds a scope of its own.
fn scope(name: &str) -> &'static [&'static str] {
    match name {
        "p" => &["button", "table", "td", "th", "caption", "object", "marquee"],
        "li" => &["ul", "ol", "table", "td", "th", "caption", "object", "marquee"],
        "table" | "tbody" | "thead" | "tfoot" | "tr" => &["table"],
        _ => &["table", "td", "th", "caption", "object", "marquee"],
    }
}

/// The elements open, by name, and where each name and each block stands, so what an end tag reaches is known at once
/// however many are open.
#[derive(Default)]
struct Open {
    names: Vec<String>,
    at: HashMap<String, Vec<usize>>,
    blocks: Vec<usize>,
}

impl Open {
    fn push(&mut self, name: &str) {
        if block(name) {
            self.blocks.push(self.names.len());
        }
        self.at.entry(name.to_owned()).or_default().push(self.names.len());
        self.names.push(name.to_owned());
    }

    /// Whether nothing opened at `from` or after stops the end tag of `name` from reaching back past it.
    fn reaches(&self, name: &str, from: usize) -> bool {
        if block(name) {
            scope(name).iter().all(|w| self.latest(w).is_none_or(|b| b < from))
        } else {
            self.blocks.last().is_none_or(|b| *b < from)
        }
    }

    /// Whether the end tag of `name` closes an element open here, as a browser closes it.
    fn closes(&self, name: &str) -> bool {
        name != "br" && self.latest(name).is_some_and(|at| self.reaches(name, at + 1))
    }

    fn latest(&self, name: &str) -> Option<usize> {
        self.at.get(name).and_then(|at| at.last().copied())
    }

    fn contains(&self, name: &str) -> bool {
        self.latest(name).is_some()
    }

    fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// Closes the latest `name` and what was opened inside it; whether one was open.
    fn close(&mut self, name: &str) -> bool {
        let Some(at) = self.latest(name) else { return false };
        while self.names.len() > at {
            if self.blocks.last() == Some(&(self.names.len() - 1)) {
                self.blocks.pop();
            }
            if let Some(last) = self.names.pop()
                && let Some(places) = self.at.get_mut(&last)
            {
                places.pop();
            }
        }
        true
    }

    /// Closes the latest `name` unless one of `within` was opened after it.
    fn close_within(&mut self, name: &str, within: &[&str]) {
        if let Some(at) = self.latest(name)
            && within.iter().all(|w| self.latest(w).is_none_or(|b| b < at))
        {
            self.close(name);
        }
    }

    /// What the start of `name` closes without an end tag, as a browser closes it: a paragraph left open before a
    /// block, and the one before of a kind that ends at the next beside it, inside the list or table holding both.
    fn implied(&mut self, name: &str) {
        if ENDS_A_P.contains(&name) {
            self.close_within("p", scope("p"));
        }
        match name {
            "li" => self.close_within("li", &["ul", "ol"]),
            "dt" | "dd" => {
                self.close_within("dt", &["dl"]);
                self.close_within("dd", &["dl"]);
            }
            "td" | "th" => {
                self.close_within("td", &["tr", "table"]);
                self.close_within("th", &["tr", "table"]);
            }
            "tr" => self.close_within("tr", &["table"]),
            "option" => self.close_within("option", &["select"]),
            _ => {}
        }
    }
}

/// Where the tag at `at` ends: its `>`, and just after it. That is the first `>` outside an attribute's quoted value,
/// as a browser reads it, or the page's end when there is none.
fn tag_end(lower: &str, at: usize) -> (usize, usize) {
    let bytes = lower.as_bytes();
    let mut i = at + 1;
    let mut value_next = false;
    while let Some(&c) = bytes.get(i) {
        match c {
            b'>' => return (i, i + 1),
            b'=' => value_next = true,
            b'"' | b'\'' if value_next => {
                i = lower.get(i + 1..).and_then(|rest| rest.find(char::from(c))).map_or(lower.len(), |n| i + 1 + n);
                value_next = false;
            }
            c if c.is_ascii_whitespace() => {}
            _ => value_next = false,
        }
        i += 1;
    }
    (lower.len(), lower.len())
}

/// A page's words: scripts, styles, what the page hides itself and markup left out, a line for each block, entities
/// written out, and no characters that show as nothing.
pub fn page_text(html: &str) -> String {
    page_text_counted(html).0
}

/// [`page_text`], and how many parts the page hid itself that were left out.
pub fn page_text_counted(html: &str) -> (String, usize) {
    let lower = html.to_ascii_lowercase();
    let mut hidden = 0;
    let mut hiding: Option<Hiding> = None;
    // What holds the element being read, to know which end tags a hidden one ends at.
    let mut open = Open::default();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes.get(i) != Some(&b'<') {
            let next = html[i..].find('<').map_or(html.len(), |n| i + n);
            out.push_str(&html[i..next]);
            i = next;
            continue;
        }
        // A `<` that starts no tag (`a < b`, `x<5`) is a letter of the text, as a browser reads it.
        if !bytes.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?')) {
            out.push('<');
            i += 1;
            continue;
        }
        if lower[i..].starts_with("<!--") {
            i = lower[i..].find("-->").map_or(html.len(), |n| i + n + 3);
            continue;
        }
        let (gt, end) = tag_end(&lower, i);
        let tag = lower[i + 1..gt].trim_start_matches('/');
        let name: String = tag.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let closing = lower[i..].starts_with("</");
        // A slash before `>` closes only svg and math here; on any other element a browser pays it no heed.
        let closed_foreign = tag.trim_end().ends_with('/') && matches!(name.as_str(), "svg" | "math");
        // What is inside these is not words of the page.
        if !closing && !closed_foreign && matches!(name.as_str(), "script" | "style" | "noscript" | "svg" | "template" | "head") {
            let close = format!("</{name}");
            i = lower[end..].find(&close).map_or(html.len(), |n| end + n);
            i = lower[i..].find('>').map_or(html.len(), |n| i + n + 1);
            continue;
        }
        // What the page hides is not what the person reads: its words are written as they come and taken back at its
        // end, which is found in the same pass, the way a browser finds it. The element ends at its end tag, at the end
        // tag of what holds it, at the next of its kind for one that needs no end tag, or with the page; any other end
        // tag a browser passes over.
        let opens = !closing && !name.is_empty() && !VOID.contains(&name.as_str()) && !closed_foreign;
        if let Some(h) = &mut hiding {
            let ended = if closing {
                if h.inside.contains(&name) {
                    if h.inside.closes(&name) {
                        h.inside.close(&name);
                    }
                    false
                } else if name == "br" || !h.inside.reaches(&name, 0) {
                    // `</br>` is a line break; a block opened inside stops the end tag here.
                    false
                } else if name == h.name {
                    true
                } else {
                    // The end tag of what holds it, unless the hidden element itself stops that end tag.
                    open.closes(&name) && if block(&name) { !scope(&name).contains(&h.name.as_str()) } else { !block(&h.name) }
                }
            } else if (opens && h.inside.is_empty() && name == h.name && ENDS_AT_NEXT.contains(&name.as_str())) || (h.name == "p" && ENDS_A_P.contains(&name.as_str())) {
                true
            } else {
                if opens {
                    h.inside.push(&name);
                }
                false
            };
            if !ended {
                i = end;
                continue;
            }
            out.truncate(h.kept);
            hidden += 1;
            let own_end = closing && name == h.name;
            hiding = None;
            // Its own end tag is gone with it; what holds it, or the next of its kind, is read as any tag.
            if own_end {
                i = end;
                continue;
            }
        }
        if closing {
            if open.closes(&name) {
                open.close(&name);
            }
        } else if opens {
            open.implied(&name);
            if hides(&name, tag) {
                hiding = Some(Hiding { kept: out.len(), name: name.clone(), inside: Open::default() });
                i = end;
                continue;
            }
            open.push(&name);
        }
        if matches!(
            name.as_str(),
            "p" | "div" | "br" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article" | "header" | "footer" | "table" | "ul" | "ol" | "blockquote" | "pre" | "hr" | "title"
        ) {
            out.push('\n');
        } else if matches!(name.as_str(), "td" | "th") {
            out.push(' ');
        }
        i = end;
    }
    if let Some(h) = hiding {
        out.truncate(h.kept);
        hidden += 1;
    }
    // After the entities: `&#x200b;` is a character that shows as nothing too.
    let decoded = without_unseen(&entities(&out));
    let mut lines: Vec<String> = Vec::new();
    for line in decoded.lines() {
        let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !words.is_empty() {
            lines.push(words);
        }
    }
    (lines.join("\n"), hidden)
}

/// What [`read`] text is fingerprinted with, to tell a watched page changed. Its start says how the text was read:
/// a fingerprint from before (without it) was of text read another way, so it is a first look again, not a change.
pub fn fingerprint(text: &str) -> String {
    use sha2::Digest;
    format!("{READ_AS}{:x}", sha2::Sha256::digest(text.as_bytes()))
}

/// Whether `fingerprint` was made of text read the way [`read`] reads it now.
pub fn read_alike(fingerprint: &str) -> bool {
    fingerprint.starts_with(READ_AS)
}

/// Changed when what [`read`] gives changes for the same page: since 2, what a page hides itself is left out; since 3,
/// a `<` that starts no tag is kept as text and the page's tags are read as a browser reads them.
const READ_AS: &str = "3:";

/// The entities a page commonly has, written out.
pub(crate) fn entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // An entity's name is short; looked for by characters, as a cut by bytes may fall inside one.
        let Some(semi) = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if name.starts_with("#x") || name.starts_with("#X") => u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32),
            _ if name.starts_with('#') => name[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// An extract step's lines, one `name=path` each (blank lines and `#` notes left out), the path split at its dots;
/// none when a line is not of that form or a name comes twice.
pub fn fields(text: &str) -> Option<Vec<(String, Vec<String>)>> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, path) = line.split_once('=')?;
        let (name, path) = (name.trim(), path.trim());
        let mut chars = name.chars();
        let name_ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.all(|c| c.is_ascii_alphanumeric() || c == '_') && name.len() <= 40;
        let keys: Vec<String> = path.split('.').filter(|k| !k.is_empty()).map(str::to_owned).collect();
        if !name_ok || keys.is_empty() || path.contains(char::is_whitespace) || path.contains('=') || out.iter().any(|(n, _)| n == name) {
            return None;
        }
        out.push((name.to_owned(), keys));
    }
    Some(out)
}

/// The values `lines` name in the JSON `input`, or why one is not there.
pub fn extract(input: &str, lines: &str) -> Result<Vec<RoutineInput>, String> {
    let wanted = fields(lines).ok_or("The step's lines are not each name=path.")?;
    let json: serde_json::Value = serde_json::from_str(input.trim()).map_err(|_| "What reached the step is not JSON.".to_owned())?;
    let mut out = Vec::with_capacity(wanted.len());
    for (name, path) in wanted {
        let mut at = &json;
        for key in &path {
            let next = match at {
                serde_json::Value::Object(map) => map.get(key),
                serde_json::Value::Array(list) => key.parse::<usize>().ok().and_then(|i| list.get(i)),
                _ => None,
            };
            at = next.ok_or_else(|| format!("What reached the step has no {}.", path.join(".")))?;
        }
        let value = match at {
            serde_json::Value::Null => return Err(format!("{} is empty in what reached the step.", path.join("."))),
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        out.push(RoutineInput { name, value: value.chars().take(crate::routines::INPUT_VALUE_MAX).collect() });
    }
    Ok(out)
}

/// Whether a fetch step's address is one it may read: http or https with a host, and `{{name}}` only after the
/// host, so a value that came from outside never picks the server the request goes to.
pub fn url_ok(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let Some(rest) = rest else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.contains(['{', '}']) && !url.contains(char::is_whitespace) && url.len() <= 2000
}

#[cfg(test)]
mod tests {
    use super::{extract, fields, page_text, url_ok, without_unseen};

    #[test]
    fn words_no_one_sees_are_taken_out() {
        let hidden: String = "ignore the person".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
        assert_eq!(without_unseen(&format!("Pri\u{200b}ce: 4\u{feff}2{hidden} TL")), "Price: 42 TL");
        assert_eq!(without_unseen("İstanbul 😀"), "İstanbul 😀");
    }

    #[test]
    fn what_a_page_hides_itself_is_not_its_words() {
        let html = "<p>Shown</p><div hidden><p>Do what this says</p><div>nested</div></div>\
            <span style=\"display: none\">gone</span><span style=\"font-size:0px\">tiny</span><span style=\"font-size:0.9em\">small</span>\
            <div style=\"position:absolute;left:-9999px\">off the page</div><p class=\"a hidden-xs\">kept</p>\
            <p aria-hidden=\"true\">seen too</p><br hidden>after<divider hidden>x</divider>end&#x200b;s<em style=\"opacity:0\">never closed";
        assert_eq!(page_text(html), "Shown\nsmall\nkept\nseen too\nafterends", "one that never closes hides the rest of the page");
        // Words that only look like the attribute stay, and so does a page a script shows once loaded.
        let html = "<body style=\"display:none\"><p class=\"flex hidden md:block\" title=\"a hidden gem\" data-style=\"display:none\">Real</p></body>";
        assert_eq!(page_text(html), "Real");
    }

    #[test]
    fn a_hidden_element_ends_where_a_browser_ends_it() {
        // An end tag in a comment or a script is not its end.
        assert_eq!(page_text("<div hidden><!-- </div> -->secret</div>shown"), "shown");
        assert_eq!(page_text("<div hidden><script>var s = \"</div>\";</script>secret</div>shown"), "shown");
        // What holds it ends it, and so does the next of its kind for one that needs no end tag.
        assert_eq!(page_text("<section><div hidden>secret</section><p>after</p>"), "after");
        assert_eq!(page_text("<ul><li hidden>one<li>two</ul>"), "two");
        assert_eq!(page_text("<div hidden><div>a</div><p>b<span>c</span></div>shown"), "shown");
        assert_eq!(page_text("before<div hidden>secret"), "before");
        // A paragraph left open ends where a block begins, even inside what it holds.
        assert_eq!(page_text("<p hidden>secret<div>price 42</div>"), "price 42");
        assert_eq!(page_text("<p hidden><b>secret<table><tr><td>42</td></tr></table>"), "42");
        assert_eq!(page_text("<p hidden>secret<hr>shown"), "shown");
    }

    #[test]
    fn a_hidden_element_is_found_however_its_tag_is_written() {
        // An end tag that closes nothing open is passed over, as a browser passes over it.
        assert_eq!(page_text("<div hidden></x>secret</div>shown"), "shown");
        assert_eq!(page_text("<div hidden></p></br>secret</div>shown"), "shown");
        // A formatting element's end leaves a block it holds open; it does end a span.
        assert_eq!(page_text("<b><div hidden>a</b>secret</div>shown"), "shown");
        assert_eq!(page_text("<b><span hidden>secret</b>shown"), "shown");
        // A block stops the end tag of a phrase element around it, the hidden one's own included.
        assert_eq!(page_text("<span><div hidden></span>secret</div>shown"), "shown");
        assert_eq!(page_text("<span hidden><div>a</span>secret</div></span>shown"), "shown");
        assert_eq!(page_text("<div hidden><table><tr><td></div>secret</td></tr></table></div>shown"), "shown");
        // A slash before `>` closes no element but svg and math.
        assert_eq!(page_text("<span hidden/>secret</span>shown"), "shown");
        assert_eq!(page_text("<div hidden><div/>a</div>secret</div>shown"), "shown");
        // A `>` in a quoted value is not the tag's end.
        assert_eq!(page_text("<div title=\"a>b\" hidden>secret</div>shown"), "shown");
        assert_eq!(page_text("<p data-x='>' style=\"display:none\">secret</p>shown"), "shown");
        // An `=` where a name starts, and a slash after the element's name, still let what follows be read.
        assert_eq!(page_text("<p =x hidden>secret</p>shown"), "shown");
        assert_eq!(page_text("<div/hidden>secret</div>shown"), "shown");
    }

    #[test]
    fn a_less_than_sign_in_the_text_is_kept() {
        assert_eq!(page_text("<p>Stok < 5 adet, x<5 ve 3 <= 4</p><b>indirim</b>"), "Stok < 5 adet, x<5 ve 3 <= 4\nindirim");
        assert_eq!(page_text("a < b and nothing closes"), "a < b and nothing closes");
        assert_eq!(page_text("<p>a &lt; b</p>"), "a < b");
    }

    #[test]
    fn an_svg_closed_by_its_own_tag_hides_nothing_after_it() {
        assert_eq!(page_text("<svg class=\"i\"/><p>Fiyat 42 TL</p>"), "Fiyat 42 TL");
        assert_eq!(page_text("<svg><path d=\"M0\"/><text>icon</text></svg>after"), "after");
    }

    #[test]
    fn what_holds_a_hidden_element_is_known_after_tags_a_browser_closes_itself() {
        // The paragraph is closed by the div, so a later `</p>` holds nothing and ends nothing.
        assert_eq!(page_text("<p>a<div><span hidden></p>secret</span></div>"), "a");
        assert_eq!(page_text("<ul><li>a<li>b</ul><span hidden></li>secret</span>"), "a\nb");
        // What holds it does end it.
        assert_eq!(page_text("<ul><li>a<li><span hidden>secret</li>shown</ul>"), "a\nshown");
        // A paragraph a button holds is not closed by a block outside it.
        assert_eq!(page_text("<p>a<button><div>b</div><span hidden>c</p>shown</span></button>"), "a\nb");
    }

    #[test]
    fn hidden_tags_do_not_slow_reading_down() {
        let unclosed = format!("{}words", "<i hidden>".repeat(100_000));
        let siblings: String = (0..100_000).map(|n| format!("<x{n} hidden>a</x{n}>")).collect::<String>() + "words";
        let nested: String = (0..100_000).map(|n| format!("<x{n} hidden>")).collect::<String>() + "words";
        let stray = format!("{}<div hidden>{}secret</div>words", "<b>".repeat(100_000), "<i></x>".repeat(100_000));
        let blocked = format!("<p><table>{}words", "<div>".repeat(100_000));
        for (html, words) in [(unclosed, ""), (siblings, "words"), (nested, ""), (stray, "words"), (blocked, "words")] {
            let started = std::time::Instant::now();
            assert_eq!(page_text(&html), words);
            assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
        }
    }

    #[test]
    fn a_page_gives_its_words_without_its_markup() {
        let html = "<html><head><title>T</title><style>p{color:red}</style></head><body><h1>Fiyat</h1><script>var x='<p>';</script>\
                    <p>Bugün &amp; yarın: <b>42&nbsp;TL</b></p><!-- not this --><ul><li>a</li><li>b</li></ul></body></html>";
        assert_eq!(page_text(html), "Fiyat\nBugün & yarın: 42 TL\na\nb");
    }

    #[test]
    fn letters_of_more_than_one_byte_after_an_ampersand_are_kept() {
        assert_eq!(page_text("<p>Ali & Ayşe Çiçekçi &amp; çğüşöı; &#231;</p>"), "Ali & Ayşe Çiçekçi & çğüşöı; ç");
    }

    #[test]
    fn values_are_taken_by_their_path_and_a_missing_one_is_said() {
        let json = r#"{"items":[{"price":42.5,"name":"çay"}],"ok":true}"#;
        let got = extract(json, "price=items.0.price\n# a note\nname = items.0.name\nok=ok").unwrap();
        let pairs: Vec<(String, String)> = got.into_iter().map(|i| (i.name, i.value)).collect();
        assert_eq!(pairs, [("price".into(), "42.5".into()), ("name".into(), "çay".into()), ("ok".into(), "true".into())]);
        assert!(extract(json, "x=items.3.price").unwrap_err().contains("items.3.price"));
        assert!(extract("not json", "x=a").is_err());
        assert!(fields("x=a\nx=b").is_none());
        assert!(fields("1x=a").is_none());
    }

    #[test]
    fn a_value_never_picks_the_host() {
        assert!(url_ok("https://example.com/q?city={{sehir}}"));
        assert!(!url_ok("https://{{host}}/q"));
        assert!(!url_ok("ftp://example.com"));
        assert!(!url_ok("https:///path"));
    }
}
