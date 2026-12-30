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

/// A try let through, which counts as a wrong one until it is given back.
#[derive(Debug)]
pub struct Try {
    /// The place it counts for and since when that one is counted; none for a place that is not limited.
    counted: Option<(IpAddr, i64)>,
    /// The one after which the place has to wait.
    pub last: bool,
}

impl Tries {
    /// Lets one more try of this place through, or none when it brought too many wrong ones already. It is counted
    /// before anyone looks at it: tries sent all at once would otherwise each find the place with none against it.
    pub fn take(&self, place: Option<IpAddr>, now: i64) -> Option<Try> {
        let free = Some(Try { counted: None, last: false });
        let Some(place) = place else { return free };
        let mut places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if places.len() >= PLACES && !places.contains_key(&place) {
            places.retain(|_, (since, _)| now - *since < FOR_MS);
            if places.len() >= PLACES {
                return free;
            }
        }
        let entry = places.entry(place).or_insert((now, 0));
        if now - entry.0 >= FOR_MS {
            *entry = (now, 0);
        }
        if entry.1 >= WRONG {
            return None;
        }
        entry.1 += 1;
        Some(Try { counted: Some((place, entry.0)), last: entry.1 == WRONG })
    }

    /// Takes back a try that was not wrong. One whose caller went away before its answer stays counted.
    pub fn give_back(&self, one: &Try) {
        let Some((place, since)) = one.counted else { return };
        let mut places = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(entry) = places.get_mut(&place).filter(|e| e.0 == since) else { return };
        entry.1 = entry.1.saturating_sub(1);
        if entry.1 == 0 {
            places.remove(&place);
        }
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
            assert_eq!(tries.take(bad, 0).unwrap().last, n == WRONG, "told once, at the limit");
        }
        assert!(tries.take(bad, FOR_MS - 1).is_none() && tries.take(other, 0).is_some() && tries.take(bad, FOR_MS).is_some());
        for _ in 0..100 {
            assert!(!tries.take(None, 0).unwrap().last, "callers that cannot be told apart do not shut each other out");
        }
    }

    #[test]
    fn tries_not_answered_yet_count_and_a_right_one_does_not() {
        let tries = Tries::default();
        let place = "198.51.100.7".parse().ok();
        let sent: Vec<Try> = (0..WRONG).map(|_| tries.take(place, 0).unwrap()).collect();
        assert!(tries.take(place, 0).is_none(), "none was found wrong yet, and no more are let through");
        tries.give_back(&sent[0]);
        assert!(tries.take(place, 0).is_some_and(|t| t.last) && tries.take(place, 0).is_none());
        // One given back after its time is over takes nothing from the next.
        assert!(tries.take(place, FOR_MS).is_some());
        tries.give_back(&sent[1]);
        for _ in 1..WRONG {
            assert!(tries.take(place, FOR_MS).is_some());
        }
        assert!(tries.take(place, FOR_MS).is_none());
    }
}
