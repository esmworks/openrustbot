//! The crashes of the desktop and phone apps, which each app sends to the server it opens next. Anyone signed in may
//! send theirs, so what comes is not trusted: it is cut to size, its secrets are hidden once more, and a person can
//! send only so many an hour.

use super::{DAY_MS, HOUR_MS, KEEP_MS, Unwritten, hold};
use crate::access::Caller;
use crate::api::{Body, Failure, body};
use crate::{App, now_ms};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, routing};
use protocol::{AppCrash, AppCrashes, ProblemApp, ProblemLevel};
use std::collections::VecDeque;
use std::sync::Arc;

/// The most taken from a person in an hour. The rest is let go: an app that crashes over and over says the same.
const AN_HOUR: usize = 60;
/// The most looked at in one request; an app sends fewer.
const AT_ONCE: usize = 50;
/// How many are remembered, to know one that is sent again because the answer got lost.
const REMEMBERED: usize = 2000;
/// The longest a crash's place and its app's version may be, in characters.
const PLACE: usize = 200;
const VERSION: usize = 40;

/// One an app sent: from whom, and when it came.
#[derive(PartialEq)]
struct Came {
    person: String,
    app: ProblemApp,
    at: i64,
    place: String,
}

#[derive(Default)]
pub(super) struct Lately(VecDeque<(i64, Came)>);

impl Lately {
    /// Whether to keep this one: it is not here already, and its person has not sent too many.
    fn keep(&mut self, came: Came, now: i64) -> bool {
        let of_person = self.0.iter().filter(|(at, c)| *at > now - HOUR_MS && c.person == came.person).count();
        if of_person >= AN_HOUR || self.0.iter().any(|(_, c)| *c == came) {
            return false;
        }
        if self.0.len() >= REMEMBERED {
            self.0.pop_front();
        }
        self.0.push_back((now, came));
        true
    }
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn take(unwritten: &mut Unwritten, person: &str, app: ProblemApp, crash: AppCrash, now: i64) {
    // The device's clock may be off, and what is older than problems are kept would be gone at once.
    if crash.at < now - KEEP_MS || crash.at > now + DAY_MS {
        return;
    }
    let place = crate::redact::redact(&cut(&crash.place, PLACE), &[]);
    if !unwritten.lately.keep(Came { person: person.to_owned(), app, at: crash.at, place: place.clone() }, now) {
        return;
    }
    let words = crate::redact::redact(&cut(&crash.words, crashes::LONGEST), &[]);
    let system = cut(&crash.system, PLACE);
    let sample = if system.is_empty() { format!("{place}: {words}") } else { format!("{place}: {words} ({system})") };
    hold(&mut unwritten.held, app, ProblemLevel::Crash, super::file_of(&place), &words, sample, cut(&crash.version, VERSION), crash.at.min(now));
}

/// `POST /api/problems/crashes`
async fn sent(State(app): State<Arc<App>>, Extension(caller): Extension<Caller>, b: Body<AppCrashes>) -> Result<StatusCode, Failure> {
    let given = body(b)?;
    // An app this server does not know yet is not taken for the server itself.
    if matches!(given.app, ProblemApp::Desktop | ProblemApp::Phone) {
        let mut unwritten = app.problems.lock().await;
        let now = now_ms();
        for crash in given.crashes.into_iter().take(AT_ONCE) {
            take(&mut unwritten, &caller.person.id, given.app, crash, now);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/problems/crashes", routing::post(sent))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crash(at: i64) -> AppCrash {
        AppCrash { at, place: "src/chat.rs:7".into(), words: "no row 5 with token=s3cr3t".into(), version: "1.2.3".into(), system: "macos aarch64".into() }
    }

    #[test]
    fn one_sent_twice_counts_once_and_a_person_cannot_send_without_end() {
        let now = 100 * DAY_MS;
        let mut kept = Unwritten::default();
        for at in [now, now, now - 5, now - 40 * DAY_MS, now + 2 * DAY_MS] {
            take(&mut kept, "ada", ProblemApp::Desktop, crash(at), now);
        }
        // Another person's at the same moment is another crash.
        take(&mut kept, "bo", ProblemApp::Desktop, crash(now), now);
        let held: Vec<_> = kept.held.iter().collect();
        assert_eq!(held.len(), 1);
        let ((app, source, _), h) = held[0];
        assert_eq!((*app, source.as_str(), h.count, h.version.as_str()), (ProblemApp::Desktop, "src/chat.rs", 3, "1.2.3"));
        assert!(h.sample.contains("macos aarch64") && !h.sample.contains("s3cr3t"), "{}", h.sample);

        (0..500).for_each(|i| take(&mut kept, "bo", ProblemApp::Phone, crash(now - i), now));
        let of_phone: i64 = kept.held.iter().filter(|((app, ..), _)| *app == ProblemApp::Phone).map(|(_, h)| h.count).sum();
        assert_eq!(of_phone, AN_HOUR as i64 - 1);
        take(&mut kept, "bo", ProblemApp::Phone, crash(now + HOUR_MS), now + HOUR_MS);
        assert_eq!(kept.held.iter().filter(|((app, ..), _)| *app == ProblemApp::Phone).map(|(_, h)| h.count).sum::<i64>(), of_phone + 1);
    }
}
