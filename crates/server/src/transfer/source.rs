//! The files of a transfer, read from its archive or from the folder it was unpacked into. An archive is read where it
//! is, entry by entry: it may be larger than the room left on the disk, and most of it may stay behind.

use super::NotATransfer;
use anyhow::{Context, bail};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The most files listed: an archive's list is held in memory.
const ENTRIES_MAX: usize = 500_000;

#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub size: u64,
    pub executable: bool,
    /// Where it is in the archive; 0 in a folder.
    at: usize,
}

enum Kind {
    Archive(Box<zip::ZipArchive<std::fs::File>>),
    Folder(PathBuf),
}

pub struct Source {
    kind: Kind,
    entries: BTreeMap<String, Entry>,
}

/// The names of a path written inside a transfer, when each is a plain name: none leads out of a folder or means
/// something else on another system.
pub fn names(path: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = path.split('/').map(str::to_owned).collect();
    let plain = |p: &String| !p.is_empty() && p != "." && p != ".." && !p.contains(['\\', ':']) && !p.chars().any(char::is_control);
    parts.iter().all(plain).then_some(parts)
}

impl Source {
    pub fn open(path: &Path) -> anyhow::Result<Source> {
        if path.is_dir() {
            return Ok(Source { entries: listed(path)?, kind: Kind::Folder(path.to_owned()) });
        }
        let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|_| NotATransfer)?;
        if archive.len() > ENTRIES_MAX {
            bail!("the archive holds more than {ENTRIES_MAX} files");
        }
        let mut entries = BTreeMap::new();
        for at in 0..archive.len() {
            let entry = archive.by_index_raw(at)?;
            // A link could lead anywhere, and a name that is not text or leaves its folder is no file of a transfer.
            let Ok(name) = std::str::from_utf8(entry.name_raw()) else { continue };
            if !entry.is_file() || names(name).is_none() {
                continue;
            }
            let executable = entry.unix_mode().is_some_and(|m| m & 0o111 != 0);
            entries.insert(name.to_owned(), Entry { size: entry.size(), executable, at });
        }
        Ok(Source { kind: Kind::Archive(Box::new(archive)), entries })
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// The files under `folder`, each with its path there.
    pub fn under<'a>(&'a self, folder: &str) -> impl Iterator<Item = (&'a str, &'a str, Entry)> + use<'a> {
        let prefix = format!("{}/", folder.trim_end_matches('/'));
        let from = prefix.clone();
        self.entries.range(from..).map_while(move |(name, e)| Some((name.as_str(), name.strip_prefix(&prefix)?, *e)))
    }

    /// Gives the file's bytes to `take`, never more than it is listed with: what an archive says of an entry's size is
    /// what the room was checked for.
    pub fn read_with<T>(&mut self, name: &str, take: impl FnOnce(&mut dyn Read) -> anyhow::Result<T>) -> anyhow::Result<T> {
        let entry = *self.entries.get(name).with_context(|| format!("the transfer has no {name}"))?;
        match &mut self.kind {
            Kind::Archive(archive) => take(&mut archive.by_index(entry.at)?.take(entry.size)),
            Kind::Folder(root) => take(&mut std::fs::File::open(root.join(name))?.take(entry.size)),
        }
    }

    /// The whole file when it is at most `max` bytes; none when it is missing or larger.
    pub fn read(&mut self, name: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        if self.entries.get(name).is_none_or(|e| e.size > max) {
            return Ok(None);
        }
        self.read_with(name, |r| {
            let mut out = vec![];
            r.read_to_end(&mut out)?;
            Ok(Some(out))
        })
    }

    /// [`Source::read`] as text; none for one that is not text either.
    pub fn text(&mut self, name: &str, max: u64) -> anyhow::Result<Option<String>> {
        Ok(self.read(name, max)?.and_then(|b| String::from_utf8(b).ok()))
    }
}

fn listed(root: &Path) -> anyhow::Result<BTreeMap<String, Entry>> {
    let mut entries = BTreeMap::new();
    let mut stack = vec![(root.to_owned(), String::new())];
    while let Some((dir, inside)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).with_context(|| format!("read {}", dir.display()))? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            let name = if inside.is_empty() { name } else { format!("{inside}/{name}") };
            // Not followed: a link in the folder could bring in files from anywhere on the computer.
            let kind = entry.file_type()?;
            if kind.is_dir() {
                stack.push((entry.path(), name));
            } else if kind.is_file() && names(&name).is_some() {
                if entries.len() >= ENTRIES_MAX {
                    bail!("the folder holds more than {ENTRIES_MAX} files");
                }
                let meta = entry.metadata()?;
                entries.insert(name, Entry { size: meta.len(), executable: executable(&meta), at: 0 });
            }
        }
    }
    Ok(entries)
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn executable(_meta: &std::fs::Metadata) -> bool {
    false
}
