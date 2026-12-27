//! This app's own crashes. Each is written to a file as it happens, and sent to the server the app opens next, whose
//! owner finds it in Settings › Problems. A panic anywhere in the app counts, also one that ended only a part of it; a
//! crash inside the system's own code (the graphics driver, a system framework) ends the app without one, and is not
//! seen here.

use crate::Host;
use protocol::{AppCrash, AppCrashes, ProblemApp};
use std::path::PathBuf;

/// The most sent at once, the latest: a part that crashes over and over says the same each time.
const AT_ONCE: usize = 20;

/// Beside the choices saved on this computer, so a run that reads other choices has crashes of its own too.
fn file() -> Option<PathBuf> {
    Some(crate::prefs::file().parent()?.join("desktop-crashes.jsonl"))
}

/// From the start of the app on. A run without a window is a check, whose crash its maker sees at once.
pub(crate) fn keep() {
    if let Some(file) = file().filter(|_| !rune::is_headless()) {
        crashes::keep(file, env!("CARGO_PKG_VERSION"));
    }
}

fn sent(found: Vec<crashes::Crash>, system: &str) -> AppCrashes {
    let past = found.len().saturating_sub(AT_ONCE);
    let crashes = found
        .into_iter()
        .skip(past)
        .map(|c| AppCrash { at: c.at, place: c.place, words: c.words, version: c.version, system: system.to_owned() })
        .collect();
    AppCrashes { app: ProblemApp::Desktop, crashes }
}

impl Host {
    /// Sends what crashed since the last time. What does not reach the server stays for the next one, also when the
    /// server is too old to take it.
    pub(crate) fn send_crashes(&self) {
        let Some(file) = file().filter(|_| !rune::is_headless()) else { return };
        let api = self.api.clone();
        self.spawn(async move {
            let found = crashes::read(&file).ok()??;
            let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
            if found.is_empty() || api.send_crashes(&sent(found, &system)).await.is_ok() {
                let _ = crashes::forget(&file);
            }
            None
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_crashes_go_with_the_system_they_happened_on() {
        let found = (0..30).map(|at| crashes::Crash { at, place: "src/a.rs:1".into(), words: "x".into(), version: "1".into() }).collect();
        let sent = sent(found, "macos aarch64");
        assert_eq!((sent.app, sent.crashes.len()), (ProblemApp::Desktop, AT_ONCE));
        assert_eq!((sent.crashes[0].at, sent.crashes[19].at, sent.crashes[0].system.as_str()), (10, 29, "macos aarch64"));
    }
}
