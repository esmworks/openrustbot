//! A paragraph's text as a person reads it. Office keeps one sentence in several runs (a run ends where the look, the
//! spelling check or an earlier edit changed), so a word is looked for across them, and what replaces it takes the
//! look of the run it began in.

use super::xml::{El, Node};

/// Which program's paragraph it is: each writes runs, line breaks and tabs its own way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Word,
    Deck,
    /// A string of a workbook, plain or in runs.
    Cell,
}

/// What an element in a paragraph is to its text.
enum Role {
    /// Words. In a deck this is the whole run, since a line break stands between runs there.
    Text,
    Break(char),
    /// Not this paragraph's: a look, a deleted or alternative text, a paragraph in a text box.
    Skip,
    Enter,
}

fn role(kind: Kind, prefix: &str, el: &El) -> Role {
    let own = el.prefix() == prefix;
    match (kind, el.local()) {
        (_, "pPr" | "rPr" | "endParaRPr" | "p" | "Fallback" | "rPh" | "phoneticPr" | "del" | "moveFrom") => Role::Skip,
        (Kind::Word | Kind::Cell, "t") if own => Role::Text,
        (Kind::Deck, "r" | "fld") if own => Role::Text,
        // A page or column break is not a line's end in a text.
        (Kind::Word, "br") if own && el.attr_local("type").is_none_or(|t| t == "textWrapping") => Role::Break('\n'),
        (Kind::Word, "cr") if own => Role::Break('\n'),
        (Kind::Deck, "br") if own => Role::Break('\n'),
        (Kind::Word, "tab") if own => Role::Break('\t'),
        _ => Role::Enter,
    }
}

fn words(kind: Kind, el: &El) -> String {
    match kind {
        Kind::Deck => el.child("t").map(El::text).unwrap_or_default(),
        Kind::Word | Kind::Cell => el.text(),
    }
}

fn pieces(el: &El, kind: Kind, prefix: &str, out: &mut Vec<(String, bool)>) {
    for e in el.els() {
        match role(kind, prefix, e) {
            Role::Text => out.push((words(kind, e), true)),
            Role::Break(c) => out.push((c.to_string(), false)),
            Role::Skip => {}
            Role::Enter => pieces(e, kind, prefix, out),
        }
    }
}

/// The paragraph's text.
pub fn text(p: &El, kind: Kind) -> String {
    let mut out = vec![];
    pieces(p, kind, p.prefix(), &mut out);
    out.into_iter().map(|(t, _)| t).collect()
}

/// Puts `with` wherever `find` stands in the paragraph, and tells how many times it did.
pub fn replace(p: &mut El, kind: Kind, find: &str, with: &str) -> usize {
    let prefix = p.prefix().to_owned();
    let mut old = vec![];
    pieces(p, kind, &prefix, &mut old);
    let whole: String = old.iter().map(|(t, _)| t.as_str()).collect();
    let found = matches(&whole, find);
    if found.is_empty() {
        return 0;
    }
    let mut start = 0;
    let new = old.iter().map(|(t, _)| {
        let end = start + t.len();
        let mut out = String::new();
        let mut at = start;
        for &(from, to) in found.iter().filter(|(from, to)| *from < end && *to > start) {
            out.push_str(whole.get(at..from.max(at)).unwrap_or_default());
            if from >= start {
                out.push_str(with);
            }
            at = to.min(end);
        }
        let touched = at > start || !out.is_empty();
        out.push_str(whole.get(at..end).unwrap_or_default());
        start = end;
        touched.then_some(out)
    });
    let new: Vec<_> = new.collect();
    apply(p, kind, &prefix, &mut new.into_iter());
    found.len()
}

/// Where `find` stands in `text`, as first and last byte. Word puts in curved quotes and spaces a line does not break
/// at, which read the same: what is not found as written is looked for as it reads.
fn matches(text: &str, find: &str) -> Vec<(usize, usize)> {
    if find.is_empty() {
        return vec![];
    }
    let exact: Vec<_> = text.match_indices(find).map(|(i, m)| (i, i + m.len())).collect();
    if !exact.is_empty() {
        return exact;
    }
    let read_as = |c: char| match c {
        '\u{a0}' | '\u{202f}' => ' ',
        '\u{2018}' | '\u{2019}' => '\'',
        '\u{201c}' | '\u{201d}' => '"',
        c => c,
    };
    let wanted: Vec<char> = find.chars().map(read_as).collect();
    let mut out = vec![];
    let mut next = 0;
    for (i, _) in text.char_indices() {
        if i < next {
            continue;
        }
        let mut here = text.get(i..).unwrap_or_default().chars();
        if wanted.iter().all(|w| here.next().map(read_as) == Some(*w)) {
            next = text.len() - here.as_str().len();
            out.push((i, next));
        }
    }
    out
}

/// Makes `to` the paragraph's whole text, in the look of its first run.
pub fn set(p: &mut El, kind: Kind, to: &str) {
    let prefix = p.prefix().to_owned();
    let mut old = vec![];
    pieces(p, kind, &prefix, &mut old);
    let first = old.iter().position(|(_, words)| *words);
    let new: Vec<_> = old.iter().enumerate().map(|(i, _)| Some(if Some(i) == first { to.to_owned() } else { String::new() })).collect();
    apply(p, kind, &prefix, &mut new.into_iter());
    if first.is_none() && !to.is_empty() {
        let look = run_look(p, kind);
        put_run(p, kind, look, to);
    }
}

/// Writes the pieces' new texts back in the order they were read; none leaves a piece as it is.
fn apply(el: &mut El, kind: Kind, prefix: &str, new: &mut dyn Iterator<Item = Option<String>>) {
    let mut kids = Vec::with_capacity(el.kids.len());
    for node in std::mem::take(&mut el.kids) {
        let Node::El(mut e) = node else {
            kids.push(node);
            continue;
        };
        match role(kind, prefix, &e) {
            Role::Skip => kids.push(Node::El(e)),
            Role::Enter => {
                apply(&mut e, kind, prefix, new);
                kids.push(Node::El(e));
            }
            role @ (Role::Text | Role::Break(_)) => match (new.next().flatten(), role) {
                (None, _) => kids.push(Node::El(e)),
                (Some(t), Role::Break(_)) if t.is_empty() => {}
                (Some(t), Role::Break(_)) => kids.extend(written(kind, &El::new(e.sibling_name("t")), &t)),
                (Some(t), _) => kids.extend(written(kind, &e, &t)),
            },
        }
    }
    el.kids = kids;
}

/// `text` as `like` holds text, with its line ends and tabs as the program writes them.
fn written(kind: Kind, like: &El, text: &str) -> Vec<Node> {
    match kind {
        Kind::Cell => vec![Node::El(kept_spaces(like, text))],
        Kind::Word => {
            let mut out = vec![];
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    out.push(Node::El(El::new(like.sibling_name("br"))));
                }
                for (j, part) in line.split('\t').enumerate() {
                    if j > 0 {
                        out.push(Node::El(El::new(like.sibling_name("tab"))));
                    }
                    if !part.is_empty() || text.is_empty() {
                        out.push(Node::El(kept_spaces(like, part)));
                    }
                }
            }
            out
        }
        Kind::Deck => {
            // A field (a slide's number, a date) stays one, and holds one line.
            let lines: Vec<String> = if like.local() == "fld" { vec![text.replace('\n', " ")] } else { text.split('\n').map(str::to_owned).collect() };
            let mut out = vec![];
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    let mut br = El::new(like.sibling_name("br"));
                    br.kids.extend(like.child("rPr").cloned().map(Node::El));
                    out.push(Node::El(br));
                }
                let mut run = like.clone();
                match run.child_mut("t") {
                    Some(t) => t.set_text(line),
                    None => {
                        let mut t = El::new(like.sibling_name("t"));
                        t.set_text(line);
                        run.kids.push(Node::El(t));
                    }
                }
                out.push(Node::El(run));
            }
            out
        }
    }
}

/// A text element holding `text`, told to keep the spaces at its ends, which are dropped otherwise.
fn kept_spaces(like: &El, text: &str) -> El {
    let mut t = like.clone();
    t.set_text(text);
    if text != text.trim() || text.contains('\n') || text.contains("  ") {
        t.set("xml:space", "preserve");
    }
    t
}

/// The look a new run of the paragraph takes: its first run's, or the one kept for what is typed next.
fn run_look(p: &El, kind: Kind) -> Option<El> {
    fn first(el: &El, prefix: &str) -> Option<El> {
        el.els().find_map(|e| match e.local() {
            "r" if e.prefix() == prefix => Some(e.child("rPr").cloned().unwrap_or_else(|| El::new(e.sibling_name("rPr")))),
            "p" | "pPr" | "Fallback" | "del" => None,
            _ => first(e, prefix),
        })
    }
    if let Some(look) = first(p, p.prefix()) {
        return Some(look);
    }
    let mut look = match kind {
        Kind::Word => p.child("pPr")?.child("rPr")?.clone(),
        Kind::Deck => p.child("endParaRPr")?.clone(),
        Kind::Cell => return None,
    };
    look.name = look.sibling_name("rPr");
    look.kids.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange")));
    Some(look)
}

fn put_run(p: &mut El, kind: Kind, look: Option<El>, text: &str) {
    let mut run = El::new(p.sibling_name("r"));
    run.kids.extend(look.map(Node::El));
    let nodes = match kind {
        Kind::Deck => written(kind, &run, text),
        Kind::Word | Kind::Cell => {
            run.kids.extend(written(kind, &El::new(p.sibling_name("t")), text));
            vec![Node::El(run)]
        }
    };
    let end = p.kids.iter().position(|n| matches!(n, Node::El(e) if e.local() == "endParaRPr")).unwrap_or(p.kids.len());
    p.kids.splice(end..end, nodes);
}

/// A new paragraph saying `text`, that looks as `p` does.
pub fn alike(p: &El, kind: Kind, text: &str) -> El {
    let mut new = El::new(p.name.clone());
    new.kids = p.els().filter(|e| matches!(e.local(), "pPr" | "endParaRPr")).cloned().map(Node::El).collect();
    if let Some(look) = new.child_mut("pPr") {
        // A section's end and a noted change belong to the paragraph they were made on.
        look.kids.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "sectPr" | "pPrChange")));
    }
    let look = run_look(p, kind);
    if !text.is_empty() {
        put_run(&mut new, kind, look, text);
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::office::xml::Part;

    fn el(xml: &str) -> El {
        Part::read(xml.as_bytes()).unwrap().root
    }

    fn shown(p: El) -> String {
        let mut holder = Part::read(b"<x/>").unwrap();
        holder.root.kids.push(Node::El(p));
        String::from_utf8(holder.write()).unwrap()
    }

    const SPLIT: &str = "<w:p><w:pPr><w:jc/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Dear Mr. Sm</w:t></w:r><w:r><w:t>ith, </w:t><w:br/><w:t>we</w:t></w:r><w:del><w:r><w:delText>gone</w:delText></w:r></w:del></w:p>";

    #[test]
    fn a_word_split_over_runs_is_replaced_in_the_look_it_began_in() {
        let mut p = el(SPLIT);
        assert_eq!(text(&p, Kind::Word), "Dear Mr. Smith, \nwe");
        assert_eq!(replace(&mut p, Kind::Word, "Smith", "Çelik"), 1);
        assert_eq!(text(&p, Kind::Word), "Dear Mr. Çelik, \nwe");
        let xml = shown(p);
        assert!(xml.contains("<w:b/></w:rPr><w:t>Dear Mr. Çelik</w:t>") && xml.contains("delText"), "{xml}");
        assert_eq!(replace(&mut el(SPLIT), Kind::Word, "Jones", "x"), 0);
        // Several in one paragraph, one of them over two runs.
        let mut p = el("<w:p><w:r><w:t>aXbX</w:t></w:r><w:r><w:t>YcXY</w:t></w:r></w:p>");
        assert_eq!((replace(&mut p, Kind::Word, "XY", "-"), text(&p, Kind::Word).as_str()), (2, "aXb-c-"));
        // Curved quotes and unbroken spaces are found as they read.
        let mut p = el("<w:p><w:r><w:t>Ali\u{2019}nin 5\u{a0}</w:t></w:r><w:r><w:t>TL borcu</w:t></w:r></w:p>");
        assert_eq!((replace(&mut p, Kind::Word, "Ali'nin 5 TL", "6 TL"), text(&p, Kind::Word).as_str()), (1, "6 TL borcu"));
    }

    #[test]
    fn a_whole_text_is_set_with_its_line_ends_as_each_program_writes_them() {
        let mut p = el(SPLIT);
        set(&mut p, Kind::Word, "one\ntwo\tthree");
        assert_eq!(text(&p, Kind::Word), "one\ntwo\tthree");
        assert!(shown(p).contains("<w:t>one</w:t><w:br/><w:t>two</w:t><w:tab/><w:t>three</w:t>"));
        let mut p = el("<a:p><a:r><a:rPr sz=\"1\"/><a:t>old</a:t></a:r><a:endParaRPr sz=\"2\"/></a:p>");
        set(&mut p, Kind::Deck, "one\ntwo");
        assert_eq!(shown(p), "<x><a:p><a:r><a:rPr sz=\"1\"/><a:t>one</a:t></a:r><a:br><a:rPr sz=\"1\"/></a:br><a:r><a:rPr sz=\"1\"/><a:t>two</a:t></a:r><a:endParaRPr sz=\"2\"/></a:p></x>");
        let mut p = el("<a:p><a:endParaRPr sz=\"2\"/></a:p>");
        set(&mut p, Kind::Deck, "new");
        assert_eq!(shown(p), "<x><a:p><a:r><a:rPr sz=\"2\"/><a:t>new</a:t></a:r><a:endParaRPr sz=\"2\"/></a:p></x>");
    }

    #[test]
    fn a_paragraph_made_like_another_takes_its_look_and_nothing_else() {
        let p = el("<w:p w:id=\"1\"><w:pPr><w:pStyle/><w:sectPr/></w:pPr><w:bookmarkStart/><w:r><w:rPr><w:b/></w:rPr><w:t>x</w:t></w:r></w:p>");
        assert_eq!(shown(alike(&p, Kind::Word, "new ")), "<x><w:p><w:pPr><w:pStyle/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">new </w:t></w:r></w:p></x>");
    }

    #[test]
    fn a_text_box_in_a_paragraph_is_not_its_text_and_math_is_left_alone() {
        let p = el("<w:p><w:r><w:t>out</w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>in</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r><m:r><m:t>x</m:t></m:r></w:p>");
        assert_eq!(text(&p, Kind::Word), "out");
    }
}
