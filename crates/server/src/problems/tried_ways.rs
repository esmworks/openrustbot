//! Keeps out of the server's log what the connection library says as an error about a way to a device that was never
//! going to work. For each device it asks the TURN server to reach the device's address at home, which a TURN server
//! refuses, and asks for a relay from each of this computer's addresses, also those with no way out. That made about
//! seventeen errors of every connection that worked, and hid the ones that mean something.
//!
//! What tells of real trouble stays: a relay that was refused, a STUN server that does not answer (with its address),
//! and `relay`'s own warning when a device found no way at all.

use super::watch::Read;
use tracing::subscriber::Interest;
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::{Context, Filter};

const SOURCE: &str = "webrtc::peer_connection::transport::turn_relayer";

/// The filter for the log's layer: lets everything through but those lines.
pub struct TriedWays {
    /// Those too, for whoever is looking into a connection.
    pub shown: bool,
}

fn says_nothing(source: &str, words: &str) -> bool {
    source == SOURCE && (words.starts_with("TURN transaction timed out") || (words.starts_with("TURN permission request failed") && words.contains("error 403")))
}

impl<S: Subscriber> Filter<S> for TriedWays {
    fn enabled(&self, _: &Metadata<'_>, _: &Context<'_, S>) -> bool {
        true
    }

    // Only an error may be let go once its words are read, and the library asks that this be said beforehand: a line
    // promised to pass and then held back leaves its count of what passed wrong.
    fn callsite_enabled(&self, about: &'static Metadata<'static>) -> Interest {
        if *about.level() == Level::ERROR { Interest::sometimes() } else { Interest::always() }
    }

    // Leaves the level to the filter beside this one: without it every line of every library, down to its most
    // detailed, would be made and looked at.
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::TRACE)
    }

    fn event_enabled(&self, event: &Event<'_>, _: &Context<'_, S>) -> bool {
        let about = event.metadata();
        // What comes through the `log` crate has `log` for its target and names its module in a field.
        if self.shown || *about.level() != Level::ERROR || !["log", SOURCE].contains(&about.target()) {
            return true;
        }
        let mut read = Read::default();
        event.record(&mut read);
        !says_nothing(read.log_target.as_deref().unwrap_or(about.target()), &read.words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::filter::{EnvFilter, FilterExt};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::{Layer, Registry};

    struct Log(Arc<Mutex<Vec<String>>>);

    impl<S: Subscriber> Layer<S> for Log {
        fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
            let mut read = Read::default();
            event.record(&mut read);
            self.0.lock().unwrap().push(read.words);
        }
    }

    #[test]
    fn the_log_is_no_more_detailed_with_it() {
        for shown in [false, true] {
            let both = FilterExt::<Registry>::and(EnvFilter::new("info,sqlx=warn"), TriedWays { shown });
            assert_eq!(Filter::<Registry>::max_level_hint(&both), Some(LevelFilter::INFO));
        }
    }

    #[test]
    fn only_ways_that_were_never_going_to_work_stay_out_of_the_log() {
        let lines = Arc::new(Mutex::new(vec![]));
        // Beside the watch, as in the server.
        let log = FilterExt::<Registry>::and(EnvFilter::new("info"), TriedWays { shown: false });
        let (watch, mut heard) = super::super::watch();
        tracing::subscriber::with_default(tracing_subscriber::registry().with(Log(lines.clone()).with_filter(log)).with(watch.with_filter(LevelFilter::WARN)), || {
            let refused = "TURN permission request failed: CreatePermission error response (error 403: Forbidden IP)";
            tracing::error!(target: "webrtc::peer_connection::transport::turn_relayer", "{refused}");
            // As the library's lines arrive: through the `log` crate.
            tracing::error!(target: "log", { log.target = SOURCE }, "{refused}");
            tracing::error!(target: "log", { log.target = SOURCE }, "TURN transaction timed out: TransactionId([1])");

            tracing::error!(target: "log", { log.target = SOURCE }, "TURN allocation failed from a to b: 401");
            tracing::error!(target: "log", { log.target = SOURCE }, "TURN permission request failed: (error 508: Insufficient Capacity)");
            tracing::error!(target: "log", { log.target = "other" }, "TURN transaction timed out");
            tracing::error!(target: "server::chats", "cannot read the chat");
            tracing::warn!(target: "relay::host", "a device found no way to this server");
        });
        // What stays out of the log is not held back from the watch, which judges for itself.
        let heard: Vec<_> = std::iter::from_fn(|| heard.try_recv().ok()).map(|s| s.source).collect();
        assert_eq!(heard, ["other", "server::chats", "relay::host"]);
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("403") || l.contains("TransactionId")), "{lines:?}");
    }
}
