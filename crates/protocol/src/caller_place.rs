//! Where on the network a caller is, for limits kept per place.

use std::net::{IpAddr, Ipv6Addr};

/// The caller's place, from the address the connection came from and what the proxy header says; none when only a proxy
/// that does not say is known.
///
/// A connection from this machine or a private network is the proxy in front of the service, which writes the caller's
/// address in the header. The last address there is the one the proxy itself saw; those before it are the caller's own
/// words. A connection from anywhere else is the caller, and what it writes in the header is not read.
pub fn seen(peer: IpAddr, said: Option<&str>) -> Option<IpAddr> {
    let peer = peer.to_canonical();
    if !near(peer) {
        return Some(network(peer));
    }
    let said = said?.rsplit(',').next()?.trim().parse::<IpAddr>().ok()?.to_canonical();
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
