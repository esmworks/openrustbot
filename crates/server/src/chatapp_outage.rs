//! A chat app that cannot be reached: what its link shows while the listener keeps trying. Without it the bot's page
//! said it was connected through a whole outage, and the person wondered why nothing was answered.

use tokio_tungstenite::tungstenite::Error;

/// The tries in a row that fail before the link says so. The first comes back within seconds after a socket the app
/// closed or a server that restarts, which the person need not hear of.
const SHOWN_FROM: u32 = 3;

/// What the link shows after `failed` tries in a row; none while it may be a passing fault. `why` holds no address:
/// some hold a token or a ticket.
pub(crate) fn shown(label: &str, failed: u32, why: &str) -> Option<String> {
    (failed >= SHOWN_FROM).then(|| format!("{label} cannot be reached now, so messages to the bot wait; it is tried again by itself. ({why})"))
}

/// Why a socket could not be opened, without its address.
pub(crate) fn socket_failed(e: Error) -> String {
    match e {
        Error::Io(e) => e.to_string(),
        Error::Tls(e) => e.to_string(),
        Error::Http(answer) => format!("the socket's address answered {}", answer.status()),
        _ => "the socket could not be opened".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outage_is_shown_once_it_lasts_and_never_with_an_address() {
        assert_eq!(shown("Slack", 2, "no answer"), None);
        assert!(shown("Slack", 3, "no answer").is_some_and(|s| s.contains("Slack cannot be reached") && s.contains("no answer")));
        let e = Error::Url(tokio_tungstenite::tungstenite::error::UrlError::UnableToConnect("wss://x.example/?ticket=abc".into()));
        assert!(!socket_failed(e).contains("abc"));
    }
}
