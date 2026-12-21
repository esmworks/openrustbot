//! A second try for opening a page when the first failed on the way there rather than at the site. A laptop moving
//! between networks, a VPN coming up or a connection dropped halfway makes the browser give up on a page that opens
//! fine a moment later; without a second try the bot reads that as the site being down and gives up or goes around
//! it. An answer from the site itself (no such name, refused, a certificate it does not trust) would only fail the
//! same way again, so those are told at once, as before.

use std::time::Duration;

/// How long to wait before the second try: long enough for a changed network to come up, short enough to go unnoticed.
pub(crate) const PAUSE: Duration = Duration::from_millis(1500);

/// The browser's error names for a connection lost on the way, which a moment later usually works.
const PASSING: &[&str] = &[
    "ERR_NETWORK_CHANGED",
    "ERR_NETWORK_IO_SUSPENDED",
    "ERR_INTERNET_DISCONNECTED",
    "ERR_CONNECTION_RESET",
    "ERR_CONNECTION_CLOSED",
    "ERR_CONNECTION_ABORTED",
    "ERR_EMPTY_RESPONSE",
];

/// Whether the browser's error text `error` names a connection lost on the way rather than an answer from the site.
pub(crate) fn passing(error: &str) -> bool {
    PASSING.iter().any(|name| error.contains(name))
}

/// One try at opening a page: the browser's error text when it did not open.
pub(crate) trait Open {
    fn open(&mut self) -> impl Future<Output = anyhow::Result<Option<String>>> + Send;
}

/// Opens with `page`, and once more after `pause` when the first try failed with a passing error. What the last try
/// gave is the answer.
pub(crate) async fn open_twice(pause: Duration, page: &mut impl Open) -> anyhow::Result<Option<String>> {
    match page.open().await? {
        Some(error) if passing(&error) => {
            tracing::info!("the page did not open ({error}); trying once more");
            tokio::time::sleep(pause).await;
            page.open().await
        }
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A browser that answers each try with the next of its answers.
    struct Fake {
        answers: Vec<Option<String>>,
        tries: usize,
    }

    impl Open for Fake {
        async fn open(&mut self) -> anyhow::Result<Option<String>> {
            let answer = self.answers.get(self.tries).cloned().flatten();
            self.tries += 1;
            Ok(answer)
        }
    }

    /// Runs `open_twice` over `answers` in turn and gives its answer with how many tries it made.
    async fn run(answers: &[Option<&str>]) -> (Option<String>, usize) {
        let mut fake = Fake { answers: answers.iter().map(|a| a.map(str::to_owned)).collect(), tries: 0 };
        let got = open_twice(Duration::ZERO, &mut fake).await.expect("the tries do not fail");
        (got, fake.tries)
    }

    #[test]
    fn only_a_connection_lost_on_the_way_is_passing() {
        assert!(passing("net::ERR_NETWORK_CHANGED"));
        assert!(passing("net::ERR_CONNECTION_RESET"));
        assert!(!passing("net::ERR_NAME_NOT_RESOLVED"));
        assert!(!passing("net::ERR_CONNECTION_REFUSED"));
        assert!(!passing("net::ERR_CERT_AUTHORITY_INVALID"));
        assert!(!passing("net::ERR_INVALID_AUTH_CREDENTIALS"));
    }

    #[tokio::test]
    async fn a_changed_network_is_tried_once_more_and_the_page_opens() {
        assert_eq!(run(&[Some("net::ERR_NETWORK_CHANGED"), None]).await, (None, 2));
    }

    #[tokio::test]
    async fn a_second_passing_error_is_told_and_not_tried_a_third_time() {
        let got = run(&[Some("net::ERR_NETWORK_CHANGED"), Some("net::ERR_NETWORK_CHANGED"), None]).await;
        assert_eq!(got, (Some("net::ERR_NETWORK_CHANGED".to_owned()), 2));
    }

    #[tokio::test]
    async fn an_answer_from_the_site_is_told_at_once() {
        assert_eq!(run(&[Some("net::ERR_NAME_NOT_RESOLVED"), None]).await, (Some("net::ERR_NAME_NOT_RESOLVED".to_owned()), 1));
    }

    #[tokio::test]
    async fn a_page_that_opens_is_opened_once() {
        assert_eq!(run(&[None, None]).await, (None, 1));
    }
}
