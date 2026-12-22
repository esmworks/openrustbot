//! A Word file: its text as numbered paragraphs, and the headers, footers and notes beside it, whose words can be
//! replaced.

use super::flow::{self, Flow};
use super::package::{Package, Room};
use super::text::{self, Kind};
use super::xml::{El, Part};
use std::collections::HashMap;

pub struct Word {
    pub pkg: Package,
    name: String,
    pub tree: Part,
    pub flow: Flow,
    /// The parts beside the text, each with what it is.
    beside: Vec<(String, String, Part)>,
}

impl Word {
    pub fn open(pkg: Package, name: &str) -> anyhow::Result<Word> {
        let mut room = Room::new();
        let mut tree = pkg.tree_in(name, &mut room)?;
        let flow = Flow::of(&mut tree.root, Kind::Word);
        let mut beside: Vec<(String, String, Part)> = vec![];
        for rel in pkg.rels(name)? {
            let what = match rel.kind.as_str() {
                "header" => "Header",
                "footer" => "Footer",
                "footnotes" => "Footnotes",
                "endnotes" => "Endnotes",
                _ => continue,
            };
            let Some(part) = rel.to.filter(|p| pkg.get(p).is_some() && beside.iter().all(|(n, _, _)| n != p)) else { continue };
            let read = pkg.tree_in(&part, &mut room)?;
            beside.push((part, what.to_owned(), read));
        }
        Ok(Word { name: name.to_owned(), tree, flow, beside, pkg })
    }

    pub fn replace(&mut self, find: &str, with: &str) -> usize {
        let own = flow::replace(&mut self.tree.root, Kind::Word, find, with);
        own + self.beside.iter_mut().map(|(_, _, p)| flow::replace(&mut p.root, Kind::Word, find, with)).sum::<usize>()
    }

    pub fn finish(mut self) -> Package {
        self.pkg.put(&self.name, self.tree.write());
        for (name, _, part) in &self.beside {
            self.pkg.put(name, part.write());
        }
        self.pkg
    }

    /// The styles' names by their ids, which paragraphs name.
    fn styles(&self) -> HashMap<String, String> {
        let part = self.pkg.rels(&self.name).ok().and_then(|r| r.into_iter().find(|r| r.kind == "styles")?.to);
        let tree = part.and_then(|p| self.pkg.tree(&p).ok());
        let own = |s: &El| Some((s.attr_local("styleId")?, s.child("name")?.attr_local("val")?));
        tree.map(|t| t.root.els().filter(|s| s.local() == "style").filter_map(own).collect()).unwrap_or_default()
    }

    pub fn told(&self, from: usize, most: usize) -> String {
        let mut out = String::new();
        if from <= 1 {
            for (_, what, part) in &self.beside {
                let mut words = String::new();
                gather(&part.root, &mut words);
                if !words.trim().is_empty() {
                    out.push_str(&format!("{what}: {}\n", words.trim().replace('\n', " / ")));
                }
            }
        }
        let styles = self.styles();
        super::lines(&mut out, &self.flow, from, most, &|id| styles.get(id).cloned().unwrap_or_else(|| id.to_owned()));
        out
    }
}

fn gather(el: &El, out: &mut String) {
    for e in el.els() {
        if e.local() == "p" {
            out.push_str(&text::text(e, Kind::Word));
            out.push('\n');
        } else {
            gather(e, out);
        }
    }
}
