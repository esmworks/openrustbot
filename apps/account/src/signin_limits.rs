//! What sign-in codes may be asked for beyond the limit on one address (`start_sign_in`). Each address has its own
//! hour there, so a script asking for many addresses met no limit: it could fill strangers' mailboxes from this
//! service, and end with its mail refused everywhere. So one place on the network asks for [`FROM_ONE_PLACE`] codes an
//! hour, and addresses without an account get [`TO_NEW`] an hour between them, wherever they are asked from. Someone
//! with an account is not held by the second, or such a script would also shut everyone out. Nor is the second told to
//! whoever asks: refusing only addresses without an account would name everyone who has one. The answer comes as
//! always, after as long as a mail takes, and no mail goes out.
//!
//! The counts are kept in memory: a restart forgets an hour at most.

use axum::extract::ConnectInfo;
use axum::http::{Extensions, HeaderMap, HeaderName};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Codes one place on the network may ask for in an hour: enough for an office behind one address.
pub const FROM_ONE_PLACE: u32 = 20;
/// Codes an hour to addresses that have no account yet, all together.
pub const TO_NEW: u32 = 200;
const HOUR_MS: i64 = 3_600_000;
/// Places kept before those whose hour is over are dropped.
const PLACES_KEPT: usize = 10_000;

/// What comes of an ask for a code.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Mail,
    /// Answered like the others, but no mail goes out: the hour's for new addresses are used up.
    NoMail,
    /// The place asked for too many.
    Refuse,
}

#[derive(Clone, Copy)]
struct Hour {
    start: i64,
    count: u32,
}

impl Hour {
    fn at(self, now: i64) -> Hour {
        if now - self.start >= HOUR_MS { Hour { start: now, count: 0 } } else { self }
    }
}

#[derive(Default)]
struct Counts {
    places: HashMap<IpAddr, Hour>,
    new: Option<Hour>,
}

#[derive(Default)]
pub(crate) struct Limits {
    counts: Mutex<Counts>,
    /// How long the last mail took to send, in milliseconds.
    mail_took: AtomicU64,
}

impl Limits {
    /// Counts one code asked for from `place` (when it is known), `new` when its address has no account.
    pub(crate) fn take(&self, place: Option<IpAddr>, new: bool, now: i64) -> Ask {
        let mut counts = self.counts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let fresh = Hour { start: now, count: 0 };
        let place = place.map(|p| (p, counts.places.get(&p).copied().unwrap_or(fresh).at(now)));
        if place.is_some_and(|(_, h)| h.count >= FROM_ONE_PLACE) {
            return Ask::Refuse;
        }
        if let Some((p, hour)) = place {
            if counts.places.len() >= PLACES_KEPT {
                counts.places.retain(|_, h| now - h.start < HOUR_MS);
            }
            counts.places.insert(p, Hour { count: hour.count + 1, ..hour });
        }
        if new {
            let all = counts.new.unwrap_or(fresh).at(now);
            if all.count >= TO_NEW {
                return Ask::NoMail;
            }
            counts.new = Some(Hour { count: all.count + 1, ..all });
        }
        Ask::Mail
    }

    pub(crate) fn mailed(&self, took: Duration) {
        self.mail_took.store(u64::try_from(took.as_millis()).unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    /// Waits as long as the last mail took, so an answer without one comes no sooner.
    pub(crate) async fn as_long_as_a_mail(&self) {
        tokio::time::sleep(Duration::from_millis(self.mail_took.load(Ordering::Relaxed)).min(Duration::from_secs(30))).await;
    }
}

/// Where on the network a request came from; none when only a proxy that does not say is known.
///
/// A connection from this machine or a private network is the proxy in front of the service, which writes the caller's
/// address in `header`. The last address there is the one the proxy itself saw; those before it are the caller's own
/// words. A connection from anywhere else is the caller, and what it writes in the header is not read.
pub(crate) fn place(extensions: &Extensions, headers: &HeaderMap, header: &HeaderName) -> Option<IpAddr> {
    let peer = extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip().to_canonical())?;
    if !near(peer) {
        return Some(network(peer));
    }
    let said = headers.get_all(header).iter().next_back()?.to_str().ok()?.rsplit(',').next()?.trim().parse::<IpAddr>().ok()?.to_canonical();
    // A private address here is another proxy's, shared by everyone behind it.
    (!near(said)).then(|| network(said))
}

fn near(ip: IpAddr) -> bool {
    match ip {
        // 100.64.0.0/10 is shared behind one address by carriers, overlay networks and hosting platforms, whose proxies
        // connect from it; no caller on the open network has it.
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local() || (v4.octets()[0] == 100 && v4.octets()[1] & 0xC0 == 64),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// One household has a whole /64 of IPv6 addresses to ask from, so they count as one.
fn network(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() & !u128::from(u64::MAX))),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(peer: &str, said: &[&str]) -> Option<String> {
        let mut extensions = Extensions::new();
        extensions.insert(ConnectInfo::<SocketAddr>(SocketAddr::new(peer.parse().unwrap(), 1)));
        let header = HeaderName::from_static("x-forwarded-for");
        let mut headers = HeaderMap::new();
        for s in said {
            headers.append(&header, s.parse().unwrap());
        }
        place(&extensions, &headers, &header).map(|ip| ip.to_string())
    }

    #[test]
    fn a_caller_is_known_by_what_the_proxy_saw_not_by_what_it_says_itself() {
        assert_eq!(from("127.0.0.1", &["198.51.100.7"]).as_deref(), Some("198.51.100.7"));
        assert_eq!(from("172.17.0.1", &["1.2.3.4, 198.51.100.7"]).as_deref(), Some("198.51.100.7"), "the caller wrote the first");
        assert_eq!(from("100.64.0.5", &["198.51.100.7"]).as_deref(), Some("198.51.100.7"), "a platform's own network");
        assert_eq!(from("100.128.0.5", &["198.51.100.7"]).as_deref(), Some("100.128.0.5"), "beside that range");
        assert_eq!(from("127.0.0.1", &["1.2.3.4", "198.51.100.7"]).as_deref(), Some("198.51.100.7"));
        assert_eq!(from("203.0.113.9", &["1.2.3.4"]).as_deref(), Some("203.0.113.9"), "no proxy in between");
        assert_eq!(from("::ffff:203.0.113.9", &[]).as_deref(), Some("203.0.113.9"));
        assert_eq!(from("127.0.0.1", &[]), None);
        assert_eq!(from("127.0.0.1", &["10.0.0.4"]), None, "everyone behind another proxy is not one caller");
        assert_eq!(from("127.0.0.1", &["2001:db8:1:2:3:4:5:6"]), from("127.0.0.1", &["2001:db8:1:2::9"]));
    }

    #[test]
    fn a_full_hour_of_new_addresses_leaves_those_with_an_account_in() {
        let limits = Limits::default();
        for _ in 0..TO_NEW {
            assert_eq!(limits.take(None, true, 0), Ask::Mail);
        }
        let place = "198.51.100.7".parse().ok();
        for _ in 0..FROM_ONE_PLACE {
            assert_eq!(limits.take(place, true, HOUR_MS - 1), Ask::NoMail);
        }
        assert_eq!(limits.take(place, true, HOUR_MS - 1), Ask::Refuse, "an ask without a mail counts for its place too");
        assert_eq!(limits.take(None, false, HOUR_MS - 1), Ask::Mail);
        assert_eq!(limits.take(None, true, HOUR_MS), Ask::Mail);
    }
}
