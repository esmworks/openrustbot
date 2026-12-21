//! The XML of an Office file's parts, read into a tree that writes back what it was read from: what is not changed
//! stays as the program that made the file wrote it, down to elements this server knows nothing of.

use anyhow::{Context, bail};
use std::fmt::Write as _;

/// The deepest nesting read, and the most elements: a file made to exhaust the server is refused, not opened.
const MAX_DEPTH: usize = 256;
const MAX_ELEMENTS: usize = 1_000_000;

#[derive(Debug, Clone)]
pub enum Node {
    El(El),
    /// Text, a comment or CDATA, as written.
    Raw(String),
}

#[derive(Debug, Clone, Default)]
pub struct El {
    pub name: String,
    /// Each attribute's name and its value as written (escaped).
    attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
    /// The number an edit finds this element by; none is 0. Never written out.
    pub mark: u32,
}

/// A part: what stands before its root element, and the root.
#[derive(Debug)]
pub struct Part {
    head: String,
    pub root: El,
}

impl Part {
    pub fn read(bytes: &[u8]) -> anyhow::Result<Part> {
        let text = std::str::from_utf8(bytes).context("a part of the file is not in UTF-8")?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut head = String::new();
        let mut open: Vec<El> = vec![];
        let mut rest = text;
        let mut count = 0;
        loop {
            let Some(at) = rest.find('<') else { bail!("a part of the file ends early") };
            let (words, tag) = rest.split_at(at);
            push(&mut open, &mut head, words);
            // Comments, CDATA and instructions are kept as they are.
            let kept = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")].iter().find(|(start, _)| tag.starts_with(start));
            if let Some((_, end)) = kept {
                let to = tag.find(end).context("a part of the file ends early")? + end.len();
                let (whole, after) = tag.split_at(to);
                push(&mut open, &mut head, whole);
                rest = after;
                continue;
            }
            if tag.starts_with("<!") {
                bail!("the file declares a document type, which no Office file does");
            }
            let to = tag_end(tag).context("a part of the file ends early")?;
            let inner = tag.get(1..to).unwrap_or_default();
            rest = tag.get(to + 1..).unwrap_or_default();
            let done = if inner.starts_with('/') {
                Some(open.pop().context("a part of the file closes what it did not open")?)
            } else {
                count += 1;
                if count > MAX_ELEMENTS {
                    bail!("the file is too large to work on here");
                }
                let (el, whole) = element(inner)?;
                if whole {
                    Some(el)
                } else if open.len() >= MAX_DEPTH {
                    bail!("the file is nested too deeply");
                } else {
                    open.push(el);
                    None
                }
            };
            if let Some(el) = done {
                match open.last_mut() {
                    Some(parent) => parent.kids.push(Node::El(el)),
                    None => return Ok(Part { head, root: el }),
                }
            }
        }
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = self.head.clone();
        self.root.write(&mut out);
        out.into_bytes()
    }
}

fn push(open: &mut [El], head: &mut String, words: &str) {
    if words.is_empty() {
        return;
    }
    match open.last_mut() {
        Some(el) => el.kids.push(Node::Raw(words.to_owned())),
        None => head.push_str(words),
    }
}

/// Where a tag's `>` stands, past any in its attributes' values.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (i, b) in tag.bytes().enumerate() {
        match (quote, b) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Some(i),
            (None, _) => {}
        }
    }
    None
}

/// An element of what stands between `<` and `>`, and whether it is a whole one (`<a/>`).
fn element(inner: &str) -> anyhow::Result<(El, bool)> {
    let whole = inner.ends_with('/');
    let inner = inner.strip_suffix('/').unwrap_or(inner);
    let split = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
    let (name, mut rest) = inner.split_at(split);
    if name.is_empty() {
        bail!("a part of the file has an element without a name");
    }
    let mut attrs = vec![];
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let (key, after) = rest.split_once('=').context("a part of the file has an attribute without a value")?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\'')).context("a part of the file has an attribute without quotes")?;
        let (value, after) = after.get(1..).and_then(|v| v.split_once(quote)).context("a part of the file has an attribute that does not end")?;
        attrs.push((key.trim_end().to_owned(), value.replace('"', "&quot;")));
        rest = after;
    }
    Ok((El { name: name.to_owned(), attrs, kids: vec![], mark: 0 }, whole))
}

/// Text as it is meant, its entities put back to characters.
pub fn plain(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let tail = rest.get(at..).unwrap_or_default();
        let known = tail.find(';').and_then(|end| {
            let name = tail.get(1..end)?;
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let code = name.strip_prefix('#')?;
                    let code = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end + 1))
        });
        let (c, taken) = known.unwrap_or(('&', 1));
        out.push(c);
        rest = tail.get(taken..).unwrap_or_default();
    }
    out + rest
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

impl El {
    pub fn new(name: impl Into<String>) -> El {
        El { name: name.into(), ..El::default() }
    }

    pub fn with(mut self, key: &str, value: &str) -> El {
        self.set(key, value);
        self
    }

    pub fn holding(mut self, kids: Vec<Node>) -> El {
        self.kids = kids;
        self
    }

    /// The name without its namespace's prefix. Programs pick the prefixes themselves, so elements are known by this.
    pub fn local(&self) -> &str {
        local(&self.name)
    }

    pub fn prefix(&self) -> &str {
        self.name.rsplit_once(':').map_or("", |(p, _)| p)
    }

    /// `name` in this element's own namespace.
    pub fn sibling_name(&self, name: &str) -> String {
        match self.prefix() {
            "" => name.to_owned(),
            p => format!("{p}:{name}"),
        }
    }

    /// The attribute `key`, by its whole name.
    pub fn attr(&self, key: &str) -> Option<String> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| plain(v))
    }

    /// The attribute `key`, whatever prefix it was written with, where it has one.
    pub fn attr_local(&self, key: &str) -> Option<String> {
        self.attrs.iter().find(|(k, _)| k.contains(':') && local(k) == key).map(|(_, v)| plain(v))
    }

    pub fn set(&mut self, key: &str, value: &str) {
        // A line end in an attribute is read back as a space unless it is written as its number.
        let value = crate::ooxml::esc(value).replace('\n', "&#10;").replace('\r', "&#13;").replace('\t', "&#9;");
        match self.attrs.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.attrs.push((key.to_owned(), value)),
        }
    }

    pub fn unset(&mut self, key: &str) {
        self.attrs.retain(|(k, _)| k != key);
    }

    /// Takes away the attributes whose name, without its prefix, `out` picks.
    pub fn unset_where(&mut self, out: impl Fn(&str) -> bool) {
        self.attrs.retain(|(k, _)| !out(local(k)));
    }

    /// The prefix this element gives the namespace whose address ends with `end`.
    pub fn prefix_of(&self, end: &str) -> Option<String> {
        self.attrs.iter().find(|(k, v)| k.starts_with("xmlns:") && v.ends_with(end)).map(|(k, _)| local(k).to_owned())
    }

    pub fn els(&self) -> impl Iterator<Item = &El> {
        self.kids.iter().filter_map(|n| match n {
            Node::El(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn els_mut(&mut self) -> impl Iterator<Item = &mut El> {
        self.kids.iter_mut().filter_map(|n| match n {
            Node::El(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&El> {
        self.els().find(|e| e.local() == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut El> {
        self.els_mut().find(|e| e.local() == name)
    }

    /// The text directly in this element.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for n in &self.kids {
            if let Node::Raw(raw) = n {
                match raw.strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>")) {
                    Some(data) => out.push_str(data),
                    None if raw.starts_with("<!--") || raw.starts_with("<?") => {}
                    None => out.push_str(&plain(raw)),
                }
            }
        }
        out
    }

    pub fn set_text(&mut self, text: &str) {
        self.kids = if text.is_empty() { vec![] } else { vec![Node::Raw(crate::ooxml::esc(text))] };
    }

    /// Goes over this element and all in it, a parent before what it holds.
    pub fn each_mut(&mut self, f: &mut dyn FnMut(&mut El)) {
        f(self);
        for e in self.els_mut() {
            e.each_mut(f);
        }
    }

    /// Takes out the elements below this one that `out` picks.
    pub fn drop_where(&mut self, out: &dyn Fn(&El) -> bool) {
        self.kids.retain(|n| !matches!(n, Node::El(e) if out(e)));
        for e in self.els_mut() {
            e.drop_where(out);
        }
    }

    /// Gives `f` the list the element marked `mark` stands in and its place there; none when there is no such one.
    pub fn at_mark<T>(&mut self, mark: u32, f: &mut dyn FnMut(&mut Vec<Node>, usize) -> T) -> Option<T> {
        if let Some(i) = self.kids.iter().position(|n| matches!(n, Node::El(e) if e.mark == mark)) {
            return Some(f(&mut self.kids, i));
        }
        self.els_mut().find_map(|e| e.at_mark(mark, f))
    }

    fn write(&self, out: &mut String) {
        let _ = write!(out, "<{}", self.name);
        for (k, v) in &self.attrs {
            let _ = write!(out, " {k}=\"{v}\"");
        }
        if self.kids.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for n in &self.kids {
            match n {
                Node::El(e) => e.write(out),
                Node::Raw(raw) => out.push_str(raw),
            }
        }
        let _ = write!(out, "</{}>", self.name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(xml: &str) -> String {
        String::from_utf8(Part::read(xml.as_bytes()).unwrap().write()).unwrap()
    }

    #[test]
    fn what_is_not_changed_is_written_as_it_was() {
        let xml = "<?xml version=\"1.0\"?>\n<w:a xmlns:w=\"u\" w:b=\"x &gt; y > z\"><!-- <kept> --><c/> a &amp; b<![CDATA[<raw>]]></w:a>";
        assert_eq!(there_and_back(xml), xml);
        assert_eq!(there_and_back("<a b='say \"hi\"'/>"), "<a b=\"say &quot;hi&quot;\"/>");
    }

    #[test]
    fn text_and_attributes_are_read_as_meant_and_written_safely() {
        let mut p = Part::read(b"<a k=\"1 &lt; 2\">&#199;ay &amp; s&#xfc;t<![CDATA[ & <b>]]></a>").unwrap();
        assert_eq!((p.root.text().as_str(), p.root.attr("k").as_deref()), ("Çay & süt & <b>", Some("1 < 2")));
        p.root.set_text("1 < 2 & 3");
        p.root.set("k", "a\nb\"");
        assert_eq!(String::from_utf8(p.write()).unwrap(), "<a k=\"a&#10;b&quot;\">1 &lt; 2 &amp; 3</a>");
    }

    #[test]
    fn a_broken_or_hostile_part_is_refused() {
        for bad in ["", "<a>", "<a", "</a>", "<a b=c/>", "<!DOCTYPE a [<!ENTITY x \"y\">]><a/>"] {
            assert!(Part::read(bad.as_bytes()).is_err(), "{bad}");
        }
        assert!(Part::read("<a>".repeat(300).as_bytes()).is_err());
    }
}
