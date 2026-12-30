//! Why a request did not get what it asked for: the server's refusal in its own words, and what kind of failure it was,
//! for those who do something else after one than after another.

use protocol::ErrorCode;
use reqwest::StatusCode;

/// Whether a request failed for want of reaching the server (no network, no answer in time, or a proxy in front of it
/// saying it is away, as while it is rebuilt) rather than by the server's answer: what failed that way may simply be
/// sent again later.
pub fn unreached(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<reqwest::Error>().is_some_and(|r| r.is_connect() || r.is_timeout() || r.is_request())
            || c.downcast_ref::<Away>().is_some()
    })
}

/// Whether the server itself answered that there is no such thing: asking again would not bring it. A route the server
/// does not have, or an answer cut off on its way, says nothing of the kind.
pub fn not_there(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<Refused>().is_some_and(|r| r.status == StatusCode::NOT_FOUND))
}

/// Whether the server has no such route, as one from before what was asked for. It then answers in no words of its own.
pub fn no_such_route(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<Wordless>().is_some_and(|w| w.0 == StatusCode::NOT_FOUND))
}

/// Whether the server asks for a code of the person's authenticator app, which was not given.
pub fn code_needed(e: &anyhow::Error) -> bool {
    has_code(e, ErrorCode::CodeNeeded)
}

/// Whether the code given was wrong, used already, or one too many.
pub fn code_refused(e: &anyhow::Error) -> bool {
    has_code(e, ErrorCode::CodeRefused)
}

fn has_code(e: &anyhow::Error, code: ErrorCode) -> bool {
    e.chain().any(|c| c.downcast_ref::<Refused>().is_some_and(|r| r.code == code))
}

/// The server's refusal, in its own words.
#[derive(Debug)]
struct Refused {
    status: StatusCode,
    code: ErrorCode,
    words: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.words, self.status)
    }
}

impl std::error::Error for Refused {}

/// A gateway's answer with none of the server's own words (502, 503 or 504): the server behind it is away.
#[derive(Debug)]
struct Away(StatusCode, String);

impl std::fmt::Display for Away {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the server answered {} for {}", self.0, self.1)
    }
}

impl std::error::Error for Away {}

/// Any other answer with none of the server's own words.
#[derive(Debug)]
struct Wordless(StatusCode, String);

impl std::fmt::Display for Wordless {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the server answered {} for {}", self.0, self.1)
    }
}

impl std::error::Error for Wordless {}

/// Why the server refused a request, in its own words when it gave any.
pub(crate) async fn refusal(res: reqwest::Response) -> anyhow::Error {
    let status = res.status();
    // Which call it was, without its query: an answer with no words of the server's own (a route this server does
    // not have, a proxy in between) says nothing else that tells one failing call from another.
    let path = res.url().path().to_owned();
    match res.json::<protocol::ApiError>().await {
        Ok(e) => Refused { status, code: e.code, words: e.message }.into(),
        Err(_) if matches!(status.as_u16(), 502..=504) => Away(status, path).into(),
        Err(_) => Wordless(status, path).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_servers_own_answer_says_a_thing_is_not_there() {
        let refused = |status| anyhow::Error::from(Refused { status, code: ErrorCode::NotFound, words: "No such file.".into() });
        assert!(not_there(&refused(StatusCode::NOT_FOUND)));
        assert!(!not_there(&refused(StatusCode::INTERNAL_SERVER_ERROR)));
        assert!(!not_there(&Away(StatusCode::BAD_GATEWAY, "/api".into()).into()));
        let wordless = |status| anyhow::Error::from(Wordless(status, "/api".into()));
        assert!(!not_there(&wordless(StatusCode::NOT_FOUND)));
        assert!(no_such_route(&wordless(StatusCode::NOT_FOUND)) && !no_such_route(&wordless(StatusCode::METHOD_NOT_ALLOWED)));
        assert!(!no_such_route(&refused(StatusCode::NOT_FOUND)));
        assert_eq!(refused(StatusCode::NOT_FOUND).to_string(), "No such file. (404 Not Found)");
    }
}
