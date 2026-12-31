//! Events for routines that came while the server did not run or did not answer, each a file in `<data>/trigger-spool`
//! until the server takes it (`local_events`). The `trigger` command writes them without opening the database, so it
//! needs neither its key nor the folder's lock.
//!
//! A file is named by its routine and key, so the same event written twice is one file, and it is put in place whole
//! under a name nothing had: a crash while writing leaves a temporary file, never half an event. One that no routine can
//! take is set aside with the reason, not tried again and not lost.

use anyhow::{Context, bail};
use protocol::RoutineEvent;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DIR: &str = "trigger-spool";
/// Within [`DIR`], the events no routine could take.
const REFUSED: &str = "refused";
/// The most events that wait, and that are kept set aside: a script gone wild must not fill the disk.
pub const MOST: usize = 200;
pub const KEY_MAX: usize = 200;
/// The most bytes of words an event may carry: as many as a call to a routine's address may.
pub const PAYLOAD_MAX: usize = crate::routines::GIVEN_MAX * 4;
/// A temporary file older than this was left by a crash.
const HALF_WRITTEN: Duration = Duration::from_secs(3600);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Spooled {
    pub routine: String,
    pub event: RoutineEvent,
    /// When it was written, in microseconds since the epoch: a script may write several in one millisecond.
    pub at: u64,
    /// Why no routine took it, once it was set aside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// Why `event` cannot be one, for the person who wrote the script.
pub fn check(event: &RoutineEvent) -> Result<(), String> {
    if event.key.trim().is_empty() || event.key.chars().count() > KEY_MAX || event.key.chars().any(char::is_control) {
        return Err(format!("the key must be 1 to {KEY_MAX} characters with no line breaks"));
    }
    if event.payload.len() > PAYLOAD_MAX {
        return Err(format!("the payload is longer than {PAYLOAD_MAX} bytes"));
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A key as it is remembered: whatever its characters, of one length.
pub(crate) fn digest(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))
}

fn name(routine: &str, key: &str) -> String {
    format!("{}.json", digest(&format!("{routine}\n{key}")))
}

fn events_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect()
}

fn made(dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot make {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Puts `text` at `path` whole; false when something is there already. Only its owner may read it.
fn put(path: &Path, text: &[u8]) -> anyhow::Result<bool> {
    use std::io::Write;
    let dir = path.parent().context("no folder")?;
    let mut file = tempfile::Builder::new().prefix(".half-").tempfile_in(dir)?;
    file.write_all(text)?;
    file.as_file().sync_all()?;
    match file.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e.error).with_context(|| format!("cannot write {}", path.display())),
    }
}

/// Writes the event down for the server on `data_dir`; false when one with its key waits already.
pub fn write(data_dir: &Path, routine: &str, event: RoutineEvent) -> anyhow::Result<bool> {
    if let Err(why) = check(&event) {
        bail!("{why}");
    }
    let dir = data_dir.join(DIR);
    made(&dir)?;
    let path = dir.join(name(routine, &event.key));
    if path.exists() {
        return Ok(false);
    }
    if events_in(&dir).len() >= MOST {
        bail!("{MOST} events wait for the server already; start it, or see {}", data_dir.join("server.log").display());
    }
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
    let spooled = Spooled { routine: routine.to_owned(), event, at, refused: None };
    put(&path, &serde_json::to_vec(&spooled)?)
}

/// How many events wait.
pub fn waiting(data_dir: &Path) -> usize {
    events_in(&data_dir.join(DIR)).len()
}

/// The events that wait, the oldest first. A file that holds none is set aside.
pub(crate) fn read(data_dir: &Path) -> Vec<(PathBuf, Spooled)> {
    let dir = data_dir.join(DIR);
    let mut out = vec![];
    for path in events_in(&dir) {
        match std::fs::read(&path).map_err(anyhow::Error::from).and_then(|text| Ok(serde_json::from_slice::<Spooled>(&text)?)) {
            Ok(s) => out.push((path, s)),
            Err(e) => {
                tracing::warn!(file = %path.display(), "a routine's event could not be read and was set aside: {e:#}");
                let to = dir.join(REFUSED);
                if let Err(e) = made(&to).and_then(|()| Ok(std::fs::rename(&path, to.join(path.file_name().unwrap_or_default()))?)) {
                    tracing::error!(file = %path.display(), "cannot set an event aside: {e:#}");
                }
            }
        }
    }
    out.sort_by(|(p, a), (q, b)| (a.at, p).cmp(&(b.at, q)));
    sweep(&dir);
    out
}

/// Drops the temporary files a crash left.
fn sweep(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".half-")) {
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|a| a > HALF_WRITTEN);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Sets an event aside with why it was not taken, in place of the oldest one there when there are too many.
pub(crate) fn refuse(data_dir: &Path, path: &Path, mut event: Spooled, why: &str) -> anyhow::Result<()> {
    let dir = data_dir.join(DIR).join(REFUSED);
    made(&dir)?;
    let mut there = events_in(&dir);
    there.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
    for old in there.iter().take((there.len() + 1).saturating_sub(MOST)) {
        std::fs::remove_file(old)?;
    }
    event.refused = Some(why.to_owned());
    // Named by its time too: the same event may be sent, and refused, again.
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    put(&dir.join(format!("{stem}-{}.json", event.at)), &serde_json::to_vec(&event)?)?;
    std::fs::remove_file(path)?;
    Ok(())
}

/// How many events were set aside.
pub(crate) fn refused(data_dir: &Path) -> usize {
    events_in(&data_dir.join(DIR).join(REFUSED)).len()
}

/// Moves what was set aside into `to`; how many events that were.
pub(crate) fn clear_refused(data_dir: &Path, to: &Path) -> anyhow::Result<usize> {
    let from = data_dir.join(DIR).join(REFUSED);
    let count = events_in(&from).len();
    if count > 0 {
        std::fs::create_dir_all(to)?;
        std::fs::rename(&from, to.join(DIR))?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    fn event(key: &str, payload: &str) -> RoutineEvent {
        RoutineEvent { key: key.into(), payload: payload.into() }
    }

    #[test]
    fn an_event_written_twice_waits_once_and_the_first_words_stay() {
        let dir = tempfile::tempdir().unwrap();
        assert!(write(dir.path(), "r", event("build/1", "first")).unwrap());
        assert!(!write(dir.path(), "r", event("build/1", "second")).unwrap());
        assert!(write(dir.path(), "other", event("build/1", "theirs")).unwrap(), "a key is the routine's own");
        let found = read(dir.path());
        assert_eq!(found.iter().map(|(_, s)| s.event.payload.as_str()).collect::<Vec<_>>(), ["first", "theirs"], "the oldest first");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&dir.path().join(DIR)), mode(&found[0].0)), (0o700, 0o600), "only its owner reads them");
        }
    }

    #[test]
    fn too_many_events_and_bad_ones_are_refused_before_they_reach_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", " ", "a\nb", &"k".repeat(KEY_MAX + 1)] {
            assert!(write(dir.path(), "r", event(bad, "")).is_err(), "{bad:?}");
        }
        assert!(write(dir.path(), "r", event("k", &"x".repeat(PAYLOAD_MAX + 1))).is_err());
        for n in 0..MOST {
            assert!(write(dir.path(), "r", event(&n.to_string(), "")).unwrap());
        }
        assert!(write(dir.path(), "r", event("one more", "")).is_err());
        assert!(!write(dir.path(), "r", event("0", "")).unwrap(), "one that waits is a duplicate, not one too many");
    }

    #[test]
    fn a_file_that_is_no_event_is_set_aside_and_one_refused_keeps_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "r", event("k", "words")).unwrap();
        std::fs::write(dir.path().join(DIR).join("broken.json"), "{").unwrap();
        let found = read(dir.path());
        assert_eq!((found.len(), refused(dir.path())), (1, 1));
        let (path, one) = found.into_iter().next().unwrap();
        refuse(dir.path(), &path, one, "it is off").unwrap();
        assert_eq!((waiting(dir.path()), refused(dir.path())), (0, 2));
        let to = dir.path().join("trash");
        assert_eq!(clear_refused(dir.path(), &to).unwrap(), 2);
        assert_eq!(refused(dir.path()), 0);
        let kept = events_in(&to.join(DIR)).into_iter().filter_map(|p| serde_json::from_slice::<Spooled>(&std::fs::read(p).unwrap()).ok()).collect::<Vec<_>>();
        assert_eq!((kept[0].refused.as_deref(), kept[0].event.payload.as_str()), (Some("it is off"), "words"));
    }
}
