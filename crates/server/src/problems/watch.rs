//! Hears of what goes wrong: a layer beside the one that writes the server's log, which passes each error and warning
//! on, and a panic hook, which writes to a file of its own, as the process may end before anything else is done.

use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// Where the panic hook writes, in the data folder.
pub(super) const CRASHES: &str = "crashes.jsonl";
/// The hook writes no more once the file is this long: a part that crashes over and over says the same each time.
const CRASHES_MAX: u64 = 256 * 1024;
/// How many wait to be counted; past that they are let go, as whoever logs never waits.
const WAITING: usize = 2000;
/// The most kept of one, in characters.
const LONGEST: usize = 2000;

/// An error or a warning as it was logged.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub at: i64,
    pub error: bool,
    /// The module it was logged from.
    pub source: String,
    pub words: String,
    /// What was logged with it, as `name=value`.
    pub with: Vec<String>,
}

/// The layer; what it hears comes out of the receiver `watch` gives with it.
pub struct Watch {
    to: mpsc::Sender<Seen>,
}

pub fn watch() -> (Watch, mpsc::Receiver<Seen>) {
    let (to, from) = mpsc::channel(WAITING);
    (Watch { to }, from)
}

impl<S: Subscriber> Layer<S> for Watch {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let level = *event.metadata().level();
        // The trouble of keeping problems is not itself kept: each failure would make the next.
        if level > Level::WARN || event.metadata().target().starts_with(super::OWN) {
            return;
        }
        let mut read = Read::default();
        event.record(&mut read);
        // What comes through the `log` crate names its module in a field.
        let source = read.log_target.unwrap_or_else(|| event.metadata().target().to_owned());
        let _ = self.to.try_send(Seen { at: crate::now_ms(), error: level == Level::ERROR, source, words: read.words, with: read.with });
    }
}

#[derive(Default)]
struct Read {
    words: String,
    with: Vec<String>,
    log_target: Option<String>,
}

impl Read {
    fn take(&mut self, field: &Field, value: String) {
        let value: String = value.chars().take(LONGEST).collect();
        match field.name() {
            "message" => self.words = value,
            "log.target" => self.log_target = Some(value),
            name if name.starts_with("log.") => {}
            name => self.with.push(format!("{name}={value}")),
        }
    }
}

impl Visit for Read {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.take(field, value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.take(field, format!("{value:?}"));
    }
}

/// A panic as the hook writes it, a line of JSON each.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub(super) struct Crash {
    pub(super) at: i64,
    /// The file and line it stopped at.
    pub(super) place: String,
    pub(super) words: String,
    pub(super) version: String,
}

/// Also keeps each panic from now on in the data folder, after what was done with it before.
pub fn keep_crashes(data_dir: &Path) {
    let path = data_dir.join(CRASHES);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        let words: String = info.payload_as_str().unwrap_or("a panic without words").chars().take(LONGEST).collect();
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        // Hidden here already, as the file may outlive the server or go into a backup.
        let words = crate::redact::redact(&words, &[]);
        write(&path, &Crash { at: crate::now_ms(), place, words, version: env!("CARGO_PKG_VERSION").into() });
    }));
}

/// Adds the crash to the file. A failure has nowhere to be told, as the process may be ending.
pub(super) fn write(path: &Path, crash: &Crash) {
    let Ok(mut line) = serde_json::to_vec(crash) else { return };
    line.push(b'\n');
    let mut open = std::fs::OpenOptions::new();
    open.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    if let Ok(mut file) = open.open(path)
        && file.metadata().is_ok_and(|m| m.len() < CRASHES_MAX)
    {
        let _ = file.write_all(&line);
    }
}

/// Where the crashes are while they are written down.
fn taken(data_dir: &Path) -> PathBuf {
    data_dir.join(format!("{CRASHES}.taken"))
}

/// Deletes the crashes last read, once they are kept.
pub(super) fn forget_crashes(data_dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(taken(data_dir)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The crashes written since the last look, to be forgotten once they are kept. The file is moved aside first, so a
/// crash meanwhile starts another; one moved aside before and not deleted is read again.
pub(super) fn crashes(data_dir: &Path) -> std::io::Result<Option<Vec<Crash>>> {
    let taken = taken(data_dir);
    if !taken.exists() {
        match std::fs::rename(data_dir.join(CRASHES), &taken) {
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
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn errors_and_warnings_are_heard_with_what_was_logged_with_them() {
        let (watch, mut heard) = watch();
        tracing::subscriber::with_default(tracing_subscriber::registry().with(watch), || {
            tracing::error!(target: "server::chats", chat = "c1", "cannot read the chat: {}", "gone");
            tracing::warn!(target: "webrtc::driver", "slow");
            tracing::info!("nothing wrong");
            tracing::error!(target: "server::problems", "cannot keep a problem");
        });
        let first = heard.try_recv().unwrap();
        assert!(first.error);
        assert_eq!((first.words.as_str(), first.with.as_slice()), ("cannot read the chat: gone", ["chat=c1".to_owned()].as_slice()));
        assert_eq!(first.source, "server::chats");
        let second = heard.try_recv().unwrap();
        assert_eq!((second.error, second.source.as_str()), (false, "webrtc::driver"));
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn a_crash_is_read_once_and_again_when_it_was_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let crash = Crash { at: 5, place: "src/a.rs:3".into(), words: "index out of bounds".into(), version: "1".into() };
        assert!(crashes(dir.path()).unwrap().is_none());
        write(&dir.path().join(CRASHES), &crash);
        std::fs::OpenOptions::new().append(true).open(dir.path().join(CRASHES)).unwrap().write_all(b"{\"at\":1,\"pl").unwrap();
        assert_eq!(crashes(dir.path()).unwrap().unwrap(), std::slice::from_ref(&crash));
        assert_eq!(crashes(dir.path()).unwrap().unwrap(), [crash]);
        forget_crashes(dir.path()).unwrap();
        assert!(crashes(dir.path()).unwrap().is_none());
    }
}
