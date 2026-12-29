//! Hears of what goes wrong: a layer beside the one that writes the server's log, which passes each error and warning on.

use tokio::sync::mpsc;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// How many wait to be counted; past that they are let go, as whoever logs never waits.
const WAITING: usize = 2000;
/// The most kept of one, in characters.
const LONGEST: usize = crashes::LONGEST;

/// Makes the connections to devices. It tries every way there might be and logs each that does not work as an error, also
/// when another did, so what it says is no problem; `relay` tells when a device could not be reached at all.
const TRIES_EVERY_WAY: [&str; 2] = ["webrtc", "rtc"];

fn tries_every_way(source: &str) -> bool {
    let library = source.split("::").next().unwrap_or_default();
    TRIES_EVERY_WAY.contains(&library) || library.starts_with("rtc_")
}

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
        if tries_every_way(&source) {
            return;
        }
        let _ = self.to.try_send(Seen { at: crate::now_ms(), error: level == Level::ERROR, source, words: read.words, with: read.with });
    }
}

/// What an event says, read from its fields.
#[derive(Default)]
pub(super) struct Read {
    pub(super) words: String,
    with: Vec<String>,
    pub(super) log_target: Option<String>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn errors_and_warnings_are_heard_with_what_was_logged_with_them() {
        let (watch, mut heard) = watch();
        tracing::subscriber::with_default(tracing_subscriber::registry().with(watch), || {
            tracing::error!(target: "server::chats", chat = "c1", "cannot read the chat: {}", "gone");
            tracing::warn!(target: "hyper::client", "slow");
            tracing::error!(target: "webrtc::driver", "cannot write");
            tracing::error!(target: "rtc_ice::agent", "no pairs");
            tracing::info!("nothing wrong");
            tracing::error!(target: "server::problems", "cannot keep a problem");
        });
        let first = heard.try_recv().unwrap();
        assert!(first.error);
        assert_eq!((first.words.as_str(), first.with.as_slice()), ("cannot read the chat: gone", ["chat=c1".to_owned()].as_slice()));
        assert_eq!(first.source, "server::chats");
        let second = heard.try_recv().unwrap();
        assert_eq!((second.error, second.source.as_str()), (false, "hyper::client"));
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn only_the_connection_librarys_own_words_are_left_out() {
        assert!(["webrtc::peer_connection::driver", "rtc::peer_connection::handler", "rtc_dtls::config", "webrtc"].into_iter().all(tries_every_way));
        assert!(!["relay::host", "server::webrtc", "rtcx::a", ""].into_iter().any(tries_every_way));
    }
}
