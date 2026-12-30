//! The server on this computer: finding the one running on the data folder or starting one, and starting it
//! again when it stops. When it cannot be started, the window says so at once and in full.

use super::*;
use rune::{El, text};
use session_view::palette::Pal;

/// Marks a transcript line as the reason the server here does not run: `server-trouble:<words>`.
const TROUBLE: &str = "server-trouble:";

/// The transcript's words for a line that says why the server here does not run. A plain note keeps to one line, which
/// ends before the reason: the data folder's path comes first.
fn trouble(words: &str) -> String {
    format!("{}{TROUBLE}{words}", session_view::HOST_PART)
}

/// The line [`trouble`] wrote, over as many lines as it needs.
pub(crate) fn part(p: &Pal, body: &str) -> Option<El> {
    let words = body.strip_prefix(session_view::HOST_PART)?.strip_prefix(TROUBLE)?;
    Some(text(words.to_owned()).key("server-trouble").font(rune::tok::type_::BODY).color(p.text).wrap().w_full())
}

/// Whether the local server could not be reached or started as the app opened, so there is nothing for the opening
/// screen to wait for: [`local_server`] then gives no key.
pub(crate) fn missing(s: &Host) -> bool {
    s.local_data.is_some() && s.then_open.is_none() && s.api.endpoint().key.is_empty()
}

/// Starts of a crashed server in a row that came to nothing; after `RESTART_TRIES` the app stops trying, so a
/// server that cannot start is not started again and again.
pub(crate) static FAILED_RESTARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub(crate) const RESTART_TRIES: u32 = 3;

/// Held while the app looks for, starts or replaces the local server, so the feed and the watch never start two.
pub(crate) static RESTARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How often the watch asks the local server, how long it waits for the answer, and how many unanswered asks in
/// a row (about a minute) make a hang rather than a busy moment.
pub(crate) const WATCH_EVERY: Duration = Duration::from_secs(20);
pub(crate) const ANSWER_WITHIN: Duration = Duration::from_secs(10);
pub(crate) const SILENT_ASKS: u32 = 3;

/// Watches the local server: one whose process runs but that has stopped answering is ended and started again.
/// A hung server keeps its connections open, so the feed alone would wait on it for ever.
pub(crate) async fn watch_local_server(data: std::path::PathBuf, (inbox, waker): (Inbox, Waker)) {
    let note = |text: String| {
        inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Failed(text));
        waker();
    };
    let mut silent = 0;
    loop {
        tokio::time::sleep(WATCH_EVERY).await;
        let client::local::Health::Silent(pid) = client::local::health(&data, ANSWER_WITHIN).await else {
            silent = 0;
            continue;
        };
        silent += 1;
        if silent < SILENT_ASKS {
            continue;
        }
        silent = 0;
        let _one_at_a_time = RESTARTING.lock().await;
        // It may have answered again, or been replaced, while the lock was waited for.
        if client::local::health(&data, ANSWER_WITHIN).await != client::local::Health::Silent(pid) {
            continue;
        }
        match client::local::replace(&data, pid, &client::local::server_bin(), &[]).await {
            Ok(local) => {
                *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
                note(t!("main_server_restarted_silent").into());
            }
            Err(e) => note(t!("main_server_restart_failed", why = format!("{e:#}"))),
        }
    }
}

/// Where the local server is after the connection dropped. One that crashed is started again, as opening the
/// app would; one stopped on request stays stopped. A headless check never starts one.
pub(crate) async fn find_local_server(data: &std::path::Path, headless: bool, (inbox, waker): (Inbox, Waker)) -> Option<Endpoint> {
    use client::local::Found;
    use std::sync::atomic::Ordering;
    let note = |text: String| {
        inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Failed(text));
        waker();
    };
    let _one_at_a_time = RESTARTING.lock().await;
    let found = if headless || FAILED_RESTARTS.load(Ordering::Relaxed) >= RESTART_TRIES {
        client::local::joined(data).await.map(Found::Running).unwrap_or(Found::Stopped)
    } else {
        match client::local::find_or_restart(data, &client::local::server_bin(), &[]).await {
            Ok(found) => found,
            Err(e) => {
                let tries = FAILED_RESTARTS.fetch_add(1, Ordering::Relaxed) + 1;
                if tries >= RESTART_TRIES {
                    note(trouble(&t!("main_server_crashed", tries = tries, why = format!("{e:#}"))));
                }
                return None;
            }
        }
    };
    let local = match found {
        Found::Running(local) => local,
        Found::Restarted(local) => {
            FAILED_RESTARTS.store(0, Ordering::Relaxed);
            note(t!("main_server_restarted").into());
            local
        }
        Found::Stopped => return None,
    };
    *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
    Some(local.endpoint)
}

/// The pid of the server the desktop app started in local mode (now or before it was reopened), which an update
/// starts again on its new version; quitting leaves it running. It follows the server the feed finds, so a server
/// started by hand in its place is not stopped, and a pid that ended is never signalled.
pub(crate) static STARTED: Mutex<Option<u32>> = Mutex::new(None);

pub(crate) fn local_data_dir() -> std::path::PathBuf {
    std::env::var_os("OPENRUSTBOT_DATA_DIR").map(std::path::PathBuf::from).unwrap_or_else(client::local::default_data_dir)
}

/// Whether the composer had the focus when the window last lost it.
pub(crate) static COMPOSER_HAD_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Local mode: joins the server on the data folder or starts one. A headless check only joins.
pub(crate) fn local_server(data: &std::path::Path, notes: &mut Vec<String>) -> Endpoint {
    let headless = rune::is_headless();
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            notes.push(trouble(&t!("main_local_server_failed", dir = data.display(), why = e)));
            return Endpoint { base: "http://127.0.0.1:7420".into(), key: String::new() };
        }
    };
    let found = rt.block_on(async {
        if headless {
            client::local::joined(data).await.ok_or_else(|| "no server runs there".to_owned())
        } else {
            client::local::join_or_start(data, &client::local::server_bin(), &[]).await.map_err(|e| {
                if e.is::<client::local::NewerData>() {
                    NEWER_DATA.to_owned()
                } else {
                    format!("{e:#}")
                }
            })
        }
    });
    match found {
        Ok(local) => {
            *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
            local.endpoint
        }
        Err(e) if e == NEWER_DATA => {
            notes.push(trouble(&t!("main_data_from_newer_version", dir = data.display())));
            Endpoint { base: "http://127.0.0.1:7420".into(), key: String::new() }
        }
        Err(e) => {
            notes.push(trouble(&t!("main_local_server_failed", dir = data.display(), why = e)));
            Endpoint { base: "http://127.0.0.1:7420".into(), key: String::new() }
        }
    }
}

/// Stands for [`client::local::NewerData`] in [`local_server`]'s text errors.
pub(crate) const NEWER_DATA: &str = "\u{0}newer data";

pub(crate) fn tracing_note(msg: &str) {
    eprintln!("openrustbot-desktop: {msg}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_the_server_does_not_run_is_drawn_by_the_app_and_other_notes_are_not() {
        let p = session_view::palette::pal(true);
        assert!(part(&p, &trouble("the secret key is damaged")).is_some());
        assert!(part(&p, "the secret key is damaged").is_none());
    }
}
