//! The API's answers gzipped for an app that asks for it. The lists an app reads (its bots, chats, routines, a long
//! chat's messages) are JSON that shrinks to a fifth or less, and an app on a phone's link or through the relay waits
//! on every byte. Only words are packed: pictures and other files are packed already, and a part of a file a video
//! player asks for must stay the bytes it named.

use axum::http::{HeaderMap, StatusCode, Version, header};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

/// Smaller than this, packing saves less than it costs.
const SMALLEST: u16 = 1024;

pub(crate) fn layer() -> CompressionLayer<impl Predicate> {
    let words = |_: StatusCode, _: Version, headers: &HeaderMap, _: &axum::http::Extensions| words(headers);
    CompressionLayer::new().compress_when(SizeAbove::new(SMALLEST).and(words))
}

/// Whether an answer is words worth packing: JSON or text, and not a part of something. One with a tag (a sent file)
/// is left as it is: its packed bytes would carry the same strong tag as the bytes themselves, which an app or a cache
/// that asks whether it changed would take for one another.
fn words(headers: &HeaderMap) -> bool {
    if headers.contains_key(header::CONTENT_RANGE) || headers.contains_key(header::ETAG) {
        return false;
    }
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    (kind.starts_with("application/json") || kind.starts_with("text/")) && !kind.starts_with("text/event-stream")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(kind: &str, range: bool) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_TYPE, kind.parse().unwrap());
        if range {
            h.insert(header::CONTENT_RANGE, "bytes 0-9/100".parse().unwrap());
        }
        h
    }

    #[test]
    fn json_and_text_are_packed_and_files_and_parts_are_not() {
        assert!(words(&with("application/json", false)) && words(&with("text/plain; charset=utf-8", false)));
        assert!(!words(&with("image/png", false)) && !words(&with("video/mp4", false)) && !words(&with("application/pdf", false)));
        assert!(!words(&with("text/plain", true)), "a part of a file stays the bytes asked for");
        assert!(!words(&with("text/event-stream", false)) && !words(&HeaderMap::new()));
        let mut tagged = with("text/plain", false);
        tagged.insert(header::ETAG, "\"abc\"".parse().unwrap());
        assert!(!words(&tagged), "a tagged file keeps its bytes, so its tag stays true");
    }
}
