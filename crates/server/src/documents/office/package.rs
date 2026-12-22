//! An Office file as the ZIP archive of parts it is, and the relationships that tie the parts together.

use super::xml::{El, Node, Part};
use anyhow::{Context, bail};
use std::io::Read as _;

/// The most the parts may hold once unpacked: a small archive can be made to unpack into more than the server has.
const MAX_UNPACKED: usize = 200 << 20;
/// The largest part that is worked on as a tree, which takes several times its size in memory.
pub const MAX_PART: usize = 40 << 20;
const MAX_PARTS: usize = 10_000;
/// The elements of all the parts held as trees at once: `<a/>` is four bytes in a part and some hundred in a tree, so
/// their bytes alone say little of what they take.
const MAX_ELEMENTS: usize = 2_000_000;

/// What is left for the parts of one file that are held as trees at the same time.
pub struct Room {
    bytes: usize,
    elements: usize,
}

impl Room {
    pub fn new() -> Room {
        Room { bytes: MAX_PART, elements: MAX_ELEMENTS }
    }

    /// Takes the room `data` needs as a tree, before it is read as one.
    pub fn take(&mut self, data: &[u8]) -> anyhow::Result<()> {
        let elements = data.windows(2).filter(|w| matches!(w, [b'<', next] if !matches!(next, b'/' | b'!' | b'?'))).count();
        match (self.bytes.checked_sub(data.len()), self.elements.checked_sub(elements)) {
            (Some(bytes), Some(elements)) => {
                *self = Room { bytes, elements };
                Ok(())
            }
            _ => bail!("The file is too large to work on here."),
        }
    }
}

pub struct Package {
    pub parts: Vec<(String, Vec<u8>)>,
}

/// One relationship of a part: its id, the last word of its type, and the part it leads to (none when it leads out of
/// the file).
pub struct Rel {
    pub id: String,
    pub kind: String,
    pub to: Option<String>,
}

fn number(data: &[u8], at: usize, bytes: usize) -> Option<usize> {
    let read = data.get(at..at.checked_add(bytes)?)?;
    Some(read.iter().rev().fold(0usize, |n, b| (n << 8) | usize::from(*b)))
}

impl Package {
    pub fn open(data: &[u8]) -> anyhow::Result<Package> {
        if data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            bail!("The file is protected with a password or in the old Office format (.doc, .xls, .ppt). An old one can be turned into the new format with file_convert; a protected one the person opens and saves without the password.");
        }
        Self::unzip(data).context("The file cannot be read as a Word, Excel or PowerPoint file")
    }

    fn unzip(data: &[u8]) -> anyhow::Result<Package> {
        // The archive's list of files is found from its end, which a comment of up to 64 KB may follow.
        let from = data.len().saturating_sub(22 + 0xffff);
        let end = (from..data.len().saturating_sub(21)).rev().find(|&i| data.get(i..i + 4) == Some(b"PK\x05\x06")).context("it is not a ZIP archive")?;
        let read = |at, bytes| number(data, at, bytes).context("the archive ends early");
        let (count, mut at) = (read(end + 10, 2)?, read(end + 16, 4)?);
        if count > MAX_PARTS || at == 0xffff_ffff {
            bail!("the archive is too large");
        }
        let mut parts: Vec<(String, Vec<u8>)> = Vec::with_capacity(count);
        let mut left = MAX_UNPACKED;
        for _ in 0..count {
            if data.get(at..at + 4) != Some(b"PK\x01\x02") {
                bail!("the archive's list of files is damaged");
            }
            let (flags, method, packed) = (read(at + 8, 2)?, read(at + 10, 2)?, read(at + 20, 4)?);
            let (name_len, extra, comment, header) = (read(at + 28, 2)?, read(at + 30, 2)?, read(at + 32, 2)?, read(at + 42, 4)?);
            let name = data.get(at + 46..at + 46 + name_len).context("the archive ends early")?;
            let name = String::from_utf8_lossy(name).replace('\\', "/").trim_start_matches('/').to_owned();
            at += 46 + name_len + extra + comment;
            if flags & 1 != 0 {
                bail!("the archive is protected with a password");
            }
            if name.ends_with('/') {
                continue;
            }
            let start = header + 30 + read(header + 26, 2)? + read(header + 28, 2)?;
            let bytes = data.get(start..start.saturating_add(packed)).context("the archive ends early")?;
            let mut part = Vec::new();
            match method {
                0 => part.extend_from_slice(bytes),
                8 => {
                    let most = u64::try_from(left).unwrap_or(u64::MAX).saturating_add(1);
                    flate2::read::DeflateDecoder::new(bytes).take(most).read_to_end(&mut part).context("the archive is damaged")?;
                }
                _ => bail!("the archive is packed in a way no Office program uses"),
            }
            left = left.checked_sub(part.len()).with_context(|| format!("it unpacks to more than {} MB", MAX_UNPACKED >> 20))?;
            if parts.iter().any(|(n, _)| *n == name) {
                bail!("the archive holds {name} twice");
            }
            parts.push((name, part));
        }
        Ok(Package { parts })
    }

    pub fn write(&self) -> anyhow::Result<Vec<u8>> {
        crate::ooxml::zip(&self.parts)
    }

    /// The part `name`: names are the same whatever their case.
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.parts.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, d)| d.as_slice())
    }

    pub fn put(&mut self, name: &str, data: Vec<u8>) {
        match self.parts.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some((_, d)) => *d = data,
            None => self.parts.push((name.to_owned(), data)),
        }
    }

    pub fn tree(&self, name: &str) -> anyhow::Result<Part> {
        let data = self.get(name).with_context(|| format!("The file has no part {name}, which it should."))?;
        if data.len() > MAX_PART {
            bail!("The file is too large to work on here ({name} is {} MB).", data.len() >> 20);
        }
        Part::read(data).with_context(|| format!("{name} cannot be read"))
    }

    /// The part `name` as a tree that is kept beside others, which it shares `room` with.
    pub fn tree_in(&self, name: &str, room: &mut Room) -> anyhow::Result<Part> {
        room.take(self.get(name).unwrap_or_default())?;
        self.tree(name)
    }

    /// The relationships of the part `name`; of the file itself for "".
    pub fn rels(&self, name: &str) -> anyhow::Result<Vec<Rel>> {
        let at = rels_name(name);
        if self.get(&at).is_none() {
            return Ok(vec![]);
        }
        let folder = name.rsplit_once('/').map_or("", |(f, _)| f);
        let part = self.tree(&at)?;
        Ok(part
            .root
            .els()
            .filter_map(|r| {
                let target = r.attr("Target")?;
                let outside = r.attr("TargetMode").is_some_and(|m| m == "External");
                let kind = r.attr("Type")?.rsplit('/').next().unwrap_or_default().to_owned();
                Some(Rel { id: r.attr("Id")?, kind, to: (!outside).then(|| resolved(folder, &target)) })
            })
            .collect())
    }

    /// Takes the part `name` out of the file, with its relationships and its line among the types.
    pub fn remove(&mut self, name: &str) -> anyhow::Result<()> {
        let rels = rels_name(name);
        self.parts.retain(|(n, _)| !n.eq_ignore_ascii_case(name) && !n.eq_ignore_ascii_case(&rels));
        let gone = format!("/{name}");
        self.change("[Content_Types].xml", |types| types.kids.retain(|n| !matches!(n, Node::El(e) if e.attr("PartName").is_some_and(|p| p.eq_ignore_ascii_case(&gone)))))
    }

    /// Works on the part `name` and writes it back.
    pub fn change<T>(&mut self, name: &str, f: impl FnOnce(&mut El) -> T) -> anyhow::Result<T> {
        let mut part = self.tree(name)?;
        let out = f(&mut part.root);
        self.put(name, part.write());
        Ok(out)
    }
}

/// Where the relationships of the part `name` are kept.
pub fn rels_name(name: &str) -> String {
    match name.rsplit_once('/') {
        Some((folder, file)) => format!("{folder}/_rels/{file}.rels"),
        None => format!("_rels/{name}.rels"),
    }
}

/// `target` as a part's name, from the folder of the part that names it.
fn resolved(folder: &str, target: &str) -> String {
    let whole = if target.starts_with('/') { target.to_owned() } else { format!("{folder}/{target}") };
    let mut path: Vec<&str> = vec![];
    for step in whole.split('/') {
        match step {
            "" | "." => {}
            ".." => drop(path.pop()),
            step => path.push(step),
        }
    }
    path.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_is_read_back_as_it_was_packed() {
        let parts = vec![("a.xml".to_owned(), b"<a/>".to_vec()), ("b/c.bin".to_owned(), vec![7; 5000])];
        let packed = crate::ooxml::zip(&parts).unwrap();
        assert_eq!(Package::open(&packed).unwrap().parts, parts);
        for cut in [0, 10, packed.len() / 2, packed.len() - 1] {
            assert!(Package::open(packed.get(..cut).unwrap()).is_err());
        }
        assert!(Package::open(b"\xd0\xcf\x11\xe0 old").err().unwrap().to_string().contains("password"));
    }

    #[test]
    fn a_relationship_leads_to_a_part_from_where_it_stands() {
        assert_eq!(resolved("ppt/slides", "../slideLayouts/slideLayout1.xml"), "ppt/slideLayouts/slideLayout1.xml");
        assert_eq!(resolved("xl", "/xl/worksheets/sheet1.xml"), "xl/worksheets/sheet1.xml");
        assert_eq!(resolved("", "word/document.xml"), "word/document.xml");
        assert_eq!((rels_name("word/document.xml").as_str(), rels_name("").as_str()), ("word/_rels/document.xml.rels", "_rels/.rels"));
    }
}
