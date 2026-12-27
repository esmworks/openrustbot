//! A program's own crashes. A panic hook writes each to a file, as the process may end before anything else is done;
//! the program reads the file at its next look and forgets it once the crashes are kept elsewhere. The server and the
//! desktop app both keep theirs this way.

pub mod redact;

use std::io::Write;
use std::path::{Path, PathBuf};

/// The hook writes no more once the file is this long: a part that crashes over and over says the same each time.
const FILE_MAX: u64 = 256 * 1024;
/// The most kept of one's words, in characters.
pub const LONGEST: usize = 2000;

/// A panic as the hook writes it, a line of JSON each.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Crash {
    /// In milliseconds since 1970.
    pub at: i64,
    /// The file and line it stopped at.
    pub place: String,
    pub words: String,
    pub version: String,
}

/// A panic's words without what must not be written down. The file may outlive the program, go into a backup or be sent
/// on, so this is done before anything reaches it.
fn clean(words: &str) -> String {
    let words: String = words.chars().take(LONGEST).collect();
    // With some versions of the compiler a slice cut wrong prints the text it was cut from ("byte index 3 is not a char
    // boundary; it is inside 'ş' (bytes 2..4) of `…`"), which may be what someone wrote.
    let words = match words.find("; it is inside ").or_else(|| words.find(" of `")) {
        Some(at) => format!("{} …", words.get(..at).unwrap_or_default()),
        None => words,
    };
    redact::redact(&words, &[])
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Also keeps each panic from now on in `path`, after what was done with it before.
pub fn keep(path: PathBuf, version: &'static str) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let words = info.payload_as_str().unwrap_or("a panic without words");
        // Follows a panic already written, where that one could not be carried on.
        if words.starts_with("panic in a ") {
            return;
        }
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        write(&path, &Crash { at: now_ms(), place, words: clean(words), version: version.into() });
    }));
}

/// Adds the crash to the file. A failure has nowhere to be told, as the process may be ending.
fn write(path: &Path, crash: &Crash) {
    let Ok(mut line) = serde_json::to_vec(crash) else { return };
    line.push(b'\n');
    let mut open = std::fs::OpenOptions::new();
    open.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    if let Ok(mut file) = open.open(path)
        && file.metadata().is_ok_and(|m| m.len() < FILE_MAX)
    {
        let _ = file.write_all(&line);
    }
}

/// Where the crashes are while they are kept elsewhere.
fn taken(path: &Path) -> PathBuf {
    path.with_added_extension("taken")
}

/// Deletes the crashes last read, once they are kept.
pub fn forget(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(taken(path)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The crashes written since the last look, to be forgotten once they are kept. The file is moved aside first, so a
/// crash meanwhile starts another; one moved aside before and not deleted is read again.
pub fn read(path: &Path) -> std::io::Result<Option<Vec<Crash>>> {
    let taken = taken(path);
    if !taken.exists() {
        match std::fs::rename(path, &taken) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            done => done?,
        }
    }
    // A line cut short by the end of the process is left out.
    let text = String::from_utf8_lossy(&std::fs::read(&taken)?).into_owned();
    Ok(Some(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_is_read_once_and_again_when_it_was_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crashes.jsonl");
        let crash = Crash { at: 5, place: "src/a.rs:3".into(), words: "index out of bounds".into(), version: "1".into() };
        assert!(read(&path).unwrap().is_none());
        write(&path, &crash);
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"at\":1,\"pl").unwrap();
        assert_eq!(read(&path).unwrap().unwrap(), std::slice::from_ref(&crash));
        assert_eq!(read(&path).unwrap().unwrap(), [crash]);
        forget(&path).unwrap();
        assert!(read(&path).unwrap().is_none());
    }

    #[test]
    fn a_file_that_grew_long_takes_no_more() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crashes.jsonl");
        let crash = Crash { at: 5, place: "src/a.rs:3".into(), words: "x".repeat(LONGEST), version: "1".into() };
        (0..400).for_each(|_| write(&path, &crash));
        assert!(std::fs::metadata(&path).unwrap().len() < FILE_MAX + 4096);
    }

    #[test]
    fn what_someone_wrote_and_secrets_stay_out_of_the_words() {
        for cut in ["byte index 2 is not a char boundary; it is inside 'ı' (bytes 1..3) of `my secret plan`", "byte index 99 is out of bounds of `my secret plan`"] {
            let words = clean(cut);
            assert!(words.starts_with("byte index") && !words.contains("plan"), "{words}");
        }
        assert!(!clean("refused with token=s3cr3t").contains("s3cr3t"));
        let kept = "called `Option::unwrap()` on a `None` value";
        assert_eq!(clean(kept), kept);
    }
}
