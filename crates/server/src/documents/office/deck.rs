//! A PowerPoint file: its slides in the order they are shown, each with its paragraphs numbered, and slides copied or
//! taken out with all that names them.

use super::flow::{self, Flow};
use super::package::{Package, Room, rels_name};
use super::text::{self, Kind};
use super::xml::{El, Node, Part};
use anyhow::{Context, bail};

const SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";

pub struct Slide {
    part: String,
    /// Its relationship from the presentation, and its number in the list there.
    rel: String,
    id: String,
    pub tree: Part,
    pub flow: Flow,
    notes: Option<(String, Part)>,
    gone: bool,
}

pub struct Deck {
    pub pkg: Package,
    name: String,
    tree: Part,
    /// The slides of the file as it was read, by whose numbers the edits name them.
    slides: Vec<Slide>,
    /// Those copied since, which have no number: what is done to all slides is done to them too.
    copies: Vec<Slide>,
    room: Room,
}

impl Deck {
    pub fn open(pkg: Package, name: &str) -> anyhow::Result<Deck> {
        let mut room = Room::new();
        let tree = pkg.tree_in(name, &mut room)?;
        let rels = pkg.rels(name)?;
        let mut slides = vec![];
        for s in tree.root.child("sldIdLst").into_iter().flat_map(El::els) {
            let (Some(rel), Some(id)) = (s.attr_local("id"), s.attr("id")) else { continue };
            let Some(part) = rels.iter().find(|r| r.id == rel).and_then(|r| r.to.clone()) else { continue };
            let mut slide = pkg.tree_in(&part, &mut room)?;
            let flow = Flow::of(&mut slide.root, Kind::Deck);
            let notes = match pkg.rels(&part)?.into_iter().find(|r| r.kind == "notesSlide").and_then(|r| r.to) {
                Some(n) if pkg.get(&n).is_some() => Some((n.clone(), pkg.tree_in(&n, &mut room)?)),
                _ => None,
            };
            slides.push(Slide { part, rel, id, tree: slide, flow, notes, gone: false });
        }
        if slides.is_empty() {
            bail!("The file has no slides.");
        }
        Ok(Deck { name: name.to_owned(), tree, slides, copies: vec![], room, pkg })
    }

    pub fn slide(&mut self, n: Option<usize>) -> anyhow::Result<&mut Slide> {
        let count = self.slides.len();
        let n = match n {
            Some(n) => n,
            None if count == 1 => 1,
            None => bail!("slide says which one it is, from 1 to {count}"),
        };
        let slide = n.checked_sub(1).and_then(|i| self.slides.get_mut(i)).with_context(|| format!("there is no slide {n}; there are {count}"))?;
        if slide.gone {
            bail!("slide {n} was deleted by an edit before this one");
        }
        Ok(slide)
    }

    /// Every slide the deck has now, the copies among them.
    fn kept_mut(&mut self) -> impl Iterator<Item = &mut Slide> {
        self.slides.iter_mut().filter(|s| !s.gone).chain(&mut self.copies)
    }

    /// Replaces on one slide and in its notes, or in all of them.
    pub fn replace(&mut self, slide: Option<usize>, find: &str, with: &str) -> anyhow::Result<usize> {
        let one = |s: &mut Slide| {
            let notes = s.notes.as_mut().map_or(0, |(_, n)| flow::replace(&mut n.root, Kind::Deck, find, with));
            notes + flow::replace(&mut s.tree.root, Kind::Deck, find, with)
        };
        Ok(match slide {
            Some(_) => one(self.slide(slide)?),
            None => self.kept_mut().map(one).sum(),
        })
    }

    /// A copy of a slide right after it, as the edits before have left it, without its notes and comments.
    pub fn copy(&mut self, n: usize) -> anyhow::Result<()> {
        let slide = self.slide(Some(n))?;
        let (from, id, data) = (slide.part.clone(), slide.id.clone(), slide.tree.write());
        let folder = from.rsplit_once('/').map_or("", |(f, _)| f);
        let part = super::free_name(&self.pkg, &format!("{folder}/slide"), ".xml");
        let rel = super::add_part(&mut self.pkg, &self.name, &part, "slide", SLIDE)?;
        self.room.take(&data)?;
        let mut tree = Part::read(&data)?;
        let flow = Flow::of(&mut tree.root, Kind::Deck);
        self.pkg.put(&part, data);
        if self.pkg.get(&rels_name(&from)).is_some() {
            let mut rels = self.pkg.tree(&rels_name(&from))?;
            rels.root.kids.retain(|n| !matches!(n, Node::El(e) if e.attr("Type").is_some_and(|t| t.ends_with("/notesSlide") || t.contains("comment"))));
            self.pkg.put(&rels_name(&part), rels.write());
        }
        let next = self.tree.root.child("sldIdLst").into_iter().flat_map(El::els).filter_map(|s| s.attr("id")?.parse::<u32>().ok()).max().unwrap_or(255).max(255) + 1;
        let relation = super::relation_prefix(&mut self.tree.root);
        // Its place among the slides, and in its section.
        put_after(&mut self.tree.root, &id, &mut |like| {
            let mut new = like.clone();
            new.set("id", &next.to_string());
            if new.attr_local("id").is_some() {
                new.set(&format!("{relation}:id"), &rel);
            }
            new
        });
        self.copies.push(Slide { part, rel, id: next.to_string(), tree, flow, notes: None, gone: false });
        Ok(())
    }

    pub fn delete(&mut self, n: usize) -> anyhow::Result<()> {
        self.slide(Some(n))?;
        if self.kept_mut().count() < 2 {
            bail!("a deck keeps at least one slide");
        }
        let slide = self.slides.get_mut(n - 1).context("there is no such slide")?;
        slide.gone = true;
        let (part, id, rel) = (slide.part.clone(), slide.id.clone(), slide.rel.clone());
        // Sections and shows name it too, by its number or its relationship.
        self.tree.root.drop_where(&|e| match e.local() {
            "sldId" => e.attr("id").as_deref() == Some(&id),
            "sld" => e.attr_local("id").as_deref() == Some(&rel),
            _ => false,
        });
        for kept in self.pkg.rels(&part)? {
            if let Some(own) = kept.to.filter(|_| kept.kind == "notesSlide" || kept.kind.contains("omment")) {
                self.pkg.remove(&own)?;
            }
        }
        super::drop_part(&mut self.pkg, &self.name, &rel)?;
        // A link to it from another slide would lead nowhere.
        for other in self.slides.iter_mut().filter(|s| !s.gone).chain(&mut self.copies) {
            for link in self.pkg.rels(&other.part)?.into_iter().filter(|r| r.to.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(&part))) {
                other.tree.root.drop_where(&|e| e.local().starts_with("hlink") && e.attr_local("id").as_deref() == Some(&link.id));
                super::drop_rel(&mut self.pkg, &other.part, &link.id)?;
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> Package {
        for s in self.slides.iter().filter(|s| !s.gone).chain(&self.copies) {
            self.pkg.put(&s.part, s.tree.write());
            if let Some((name, notes)) = &s.notes {
                self.pkg.put(name, notes.write());
            }
        }
        self.pkg.put(&self.name, self.tree.write());
        self.pkg
    }

    pub fn told(&self, from: usize, most: usize) -> String {
        let mut out = String::new();
        for (i, s) in self.slides.iter().enumerate().skip(from.saturating_sub(1)) {
            if out.len() > most {
                out.push_str(&format!("… more from slide {}: read on with from: {0}.\n", i + 1));
                break;
            }
            out.push_str(&format!("Slide {}:\n", i + 1));
            super::lines(&mut out, &s.flow, 1, usize::MAX, &str::to_owned);
            if let Some((_, notes)) = &s.notes {
                let mut words = String::new();
                spoken(&notes.root, &mut words);
                if !words.trim().is_empty() {
                    out.push_str(&format!("Notes: {}\n", words.trim().replace('\n', " / ")));
                }
            }
        }
        out
    }
}

/// The notes' own words, not the slide's number or date beside them.
fn spoken(el: &El, out: &mut String) {
    for e in el.els() {
        let kind = e.child("nvSpPr").and_then(|n| n.child("nvPr")).and_then(|n| n.child("ph")).and_then(|p| p.attr("type"));
        if e.local() == "sp" && kind.is_some_and(|k| k != "body") {
            continue;
        }
        if e.local() == "p" {
            out.push_str(&text::text(e, Kind::Deck));
            out.push('\n');
        } else {
            spoken(e, out);
        }
    }
}

/// Puts what `new` makes of each element that lists the slide `id` right after it.
fn put_after(el: &mut El, id: &str, new: &mut dyn FnMut(&El) -> El) {
    if let Some(at) = el.kids.iter().position(|n| matches!(n, Node::El(e) if e.local() == "sldId" && e.attr("id").as_deref() == Some(id))) {
        if let Some(Node::El(like)) = el.kids.get(at) {
            let made = new(like);
            el.kids.insert(at + 1, Node::El(made));
        }
        return;
    }
    for e in el.els_mut() {
        put_after(e, id, new);
    }
}
