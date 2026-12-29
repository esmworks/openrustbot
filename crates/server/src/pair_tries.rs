//! How often one place on the network may bring a pairing code or key that is not right. Those are far too long to
//! guess; the limit is for the server's owner, who sees in the access log that someone tries, and for the server's work.
//! What cannot be told apart, as everyone behind a proxy that does not say who calls, is not limited together: one of
//! them would shut the others out.

use axum::extract::ConnectInfo;
use axum::http::{Extensions, HeaderMap};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, PoisonError};

const WRONG: u32 = 10;
const FOR_MS: i64 = 15 * 60_000;
/// Places kept at once; past it none is added until some are over.
const PLACES: usize = 10_000;

#[derive(Default)]
pub struct Tries(Mutex<HashMap<IpAddr, (i64, u32)>>);

/// The caller's place, as the proxy in front of the server tells it.
pub(crate) fn place(extensions: &Extensions, headers: &HeaderMap) -> Option<IpAddr> {
    let peer = extensions.get::<ConnectInfo<SocketAddr>>()?.0.ip();
    protocol::caller_place::seen(peer, headers.get_all("x-forwarded-for").iter().next_back().and_then(|h| h.to_str().ok()))
}

impl Tries {
    /// Whether this place brought too many wrong ones already.
    pub fn over(&self, place: Option<IpAddr>, now: i64) -> bool {
        let places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        place.and_then(|p| places.get(&p)).is_some_and(|(since, wrong)| now - since < FOR_MS && *wrong >= WRONG)
    }

    /// Counts a wrong one; whether it is the one after which the place has to wait.
    pub fn wrong(&self, place: Option<IpAddr>, now: i64) -> bool {
        let Some(place) = place else { return false };
        let mut places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if places.len() >= PLACES && !places.contains_key(&place) {
            places.retain(|_, (since, _)| now - *since < FOR_MS);
            if places.len() >= PLACES {
                return false;
            }
        }
        let entry = places.entry(place).or_insert((now, 0));
        if now - entry.0 >= FOR_MS {
            *entry = (now, 0);
        }
        entry.1 += 1;
        entry.1 == WRONG
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_place_waits_while_the_others_go_on() {
        let tries = Tries::default();
        let (bad, other) = ("198.51.100.7".parse().ok(), "198.51.100.8".parse().ok());
        for n in 1..=WRONG {
            assert!(!tries.over(bad, 0));
            assert_eq!(tries.wrong(bad, 0), n == WRONG, "told once, at the limit");
        }
        assert!(tries.over(bad, FOR_MS - 1) && !tries.over(other, 0) && !tries.over(bad, FOR_MS));
        for _ in 0..100 {
            assert!(!tries.wrong(None, 0), "callers that cannot be told apart do not shut each other out");
        }
        assert!(!tries.over(None, 0));
    }
}
