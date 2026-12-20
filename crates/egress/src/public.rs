//! Reaching only the public web from the person's computer. A bot's browser asks for a site by name; the name is looked
//! up here and the connection goes to the address found, so a name cannot lead to the computer itself, its home or
//! office network, or a reserved range, between a check and the connection.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::net::TcpStream;

use crate::Code;

/// The ports a site is reached on: the web's own.
pub const WEB_PORTS: [u16; 2] = [80, 443];

/// The longest a connection is tried for, the name's lookup and every address it has together: an exit answers
/// within it, before the entry stops waiting (`OPEN_TIMEOUT`) and sends the connection another way.
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(20);

/// How long the next of `left` addresses is tried with `remaining` of the whole wait: its share, so an address that
/// never answers (IPv6 a home network drops) leaves the others their turn.
fn share(remaining: Duration, left: usize) -> Duration {
    remaining / u32::try_from(left.max(1)).unwrap_or(u32::MAX)
}

fn v4_blocked(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        // Documentation ranges and the old 6to4 relay: nothing a page has reason to reach.
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || (a == 192 && b == 168)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 224
}

fn v4_from(hi: u16, lo: u16) -> Ipv4Addr {
    let [a, b] = hi.to_be_bytes();
    let [c, d] = lo.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

fn v6_blocked(ip: Ipv6Addr) -> bool {
    let w = ip.segments();
    let [w0, w1, w2, w3, w4, w5, w6, w7] = w;
    if w == [0; 8] || ip == Ipv6Addr::LOCALHOST {
        return true;
    }
    // ::ffff:a.b.c.d and the old ::a.b.c.d
    if [w0, w1, w2, w3, w4] == [0; 5] && (w5 == 0xffff || w5 == 0) {
        return v4_blocked(v4_from(w6, w7));
    }
    // ::ffff:0:a.b.c.d, the translated form some stacks still accept
    if [w0, w1, w2, w3] == [0; 4] && w4 == 0xffff && w5 == 0 {
        return v4_blocked(v4_from(w6, w7));
    }
    // NAT64 for the operator's own network (64:ff9b:1::/48) leads wherever it was set up to.
    if w0 == 0x64 && w1 == 0xff9b && w2 == 1 {
        return true;
    }
    if w0 == 0x64 && w1 == 0xff9b {
        return v4_blocked(v4_from(w6, w7));
    }
    // 6to4
    if w0 == 0x2002 {
        return v4_blocked(v4_from(w1, w2));
    }
    // Teredo hides the IPv4 address it reaches; documentation and discard ranges reach nothing.
    if w0 == 0x2001 && (w1 == 0 || w1 == 0xdb8) {
        return true;
    }
    if w0 == 0x100 && [w1, w2, w3] == [0; 3] {
        return true;
    }
    (w0 & 0xfe00) == 0xfc00 // unique local
        || (w0 & 0xffc0) == 0xfe80 // link-local
        || (w0 & 0xffc0) == 0xfec0 // site-local
        || (w0 & 0xff00) == 0xff00 // multicast
}

/// The IPv4 ranges a packet filter keeps from a bot's computer: those [`blocked`] refuses, as prefixes, for a filter that
/// cannot run code (nftables, systemd's `IPAddressDeny=`). Its tests hold it to [`blocked`].
pub const FENCE_V4: &[&str] = &[
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.0.0.0/24",
    "192.0.2.0/24",
    "192.88.99.0/24",
    "192.168.0.0/16",
    "198.18.0.0/15",
    "198.51.100.0/24",
    "203.0.113.0/24",
    "224.0.0.0/3",
];

/// The IPv6 ranges a packet filter keeps from a bot's computer. A filter cannot look inside an address for the IPv4 one
/// it carries, so the forms that carry one go whole, public ones too: of those only NAT64 and 6to4 lead anywhere on the
/// wire. Nothing else that [`blocked`] lets through is in it.
pub const FENCE_V6: &[&str] = &[
    "::/96",
    "::ffff:0:0/96",
    "::ffff:0:0:0/96",
    "64:ff9b::/96",
    "64:ff9b:1::/48",
    "100::/64",
    "2001::/32",
    "2001:db8::/32",
    "2002::/16",
    "fc00::/7",
    "fe80::/10",
    "fec0::/10",
    "ff00::/8",
];

/// Whether an address must not be reached through the person's computer: that computer itself, its home or office
/// network, link-local, multicast and reserved ranges, also when an IPv6 form carries one of them inside.
pub fn blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4_blocked(v4),
        IpAddr::V6(v6) => v6_blocked(v6),
    }
}

/// The addresses to try for a name: refused when any of them is private, as a name that answers with one public
/// address and one private could be steered to the private one.
fn checked(found: Vec<SocketAddr>, name: &str) -> Result<Vec<SocketAddr>, (Code, String)> {
    if found.is_empty() {
        return Err((Code::Failed, format!("cannot resolve {name}")));
    }
    if found.iter().any(|a| blocked(a.ip())) {
        return Err((Code::Refused, name.to_owned()));
    }
    Ok(found)
}

/// Connects to `host:port` only if it is on the public web, on a web port.
pub async fn dial(host: &str, port: u16) -> Result<TcpStream, (Code, String)> {
    if !WEB_PORTS.contains(&port) {
        return Err((Code::Refused, format!("port {port}")));
    }
    dial_any_port(host, port).await
}

/// Connects to `host:port` only if it is on the public web, on any port: for a server that carries a bot's computer's
/// connections itself, where the server's own services and network must stay out of the bot's reach as they are from
/// its container.
pub async fn dial_any_port(host: &str, port: u16) -> Result<TcpStream, (Code, String)> {
    let deadline = tokio::time::Instant::now() + DIAL_TIMEOUT;
    let name = host.trim_start_matches('[').trim_end_matches(']').to_lowercase();
    let addresses = if let Ok(ip) = name.parse::<IpAddr>() {
        if blocked(ip) {
            return Err((Code::Refused, name));
        }
        vec![SocketAddr::new(ip, port)]
    } else {
        if name.is_empty() || name == "localhost" || name.ends_with(".localhost") {
            return Err((Code::Refused, name));
        }
        let lookup = tokio::time::timeout_at(deadline, tokio::net::lookup_host((name.as_str(), port))).await;
        let Ok(found) = lookup else { return Err((Code::Timeout, format!("{name} was not found in time"))) };
        checked(found.map(Iterator::collect).unwrap_or_default(), &name)?
    };
    let mut last = (Code::Failed, format!("cannot connect to {name}"));
    let count = addresses.len();
    for (i, address) in addresses.into_iter().enumerate() {
        let wait = share(deadline.saturating_duration_since(tokio::time::Instant::now()), count - i);
        match tokio::time::timeout(wait, TcpStream::connect(address)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last = (Code::Failed, e.to_string()),
            Err(_) => last = (Code::Timeout, format!("{name} did not answer")),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn this_machine_private_networks_and_their_ipv6_forms_are_blocked() {
        for text in [
            "127.0.0.1",
            "10.1.2.3",
            "172.20.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.100.1.1",
            "0.0.0.0",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fd00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:192.168.1.1",
            "::ffff:c0a8:101",
            "64:ff9b::a00:1",
            "2002:c0a8:101::1",
        ] {
            assert!(blocked(ip(text)), "{text}");
        }
    }

    #[test]
    fn private_ipv4_inside_every_ipv6_form_and_reserved_ranges_are_blocked() {
        for text in [
            "::127.0.0.1",
            "::a00:1",
            "::ffff:0:a00:1",
            "::ffff:0:127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::169.254.169.254",
            "2002:7f00:1::",
            "2002:a9fe:a9fe::1",
            "64:ff9b:1::808:808",
            "2001:0:4136:e378::1",
            "fec0::1",
            "ff05::1",
            "2001:db8::1",
            "100::1",
            "192.0.0.8",
            "198.19.255.255",
            "192.0.2.1",
            "198.51.100.7",
            "203.0.113.5",
            "240.0.0.1",
        ] {
            assert!(blocked(ip(text)), "{text}");
        }
    }

    #[test]
    fn the_fence_holds_what_is_blocked_and_nothing_public_beyond_its_ipv6_wholes() {
        fn parse(range: &str) -> (IpAddr, u8) {
            let (addr, len) = range.split_once('/').unwrap();
            (addr.parse().unwrap(), len.parse().unwrap())
        }
        fn within(ip: IpAddr, (net, len): (IpAddr, u8)) -> bool {
            match (ip, net) {
                (IpAddr::V4(ip), IpAddr::V4(net)) => {
                    let mask = u32::MAX.checked_shl(32 - u32::from(len)).unwrap_or(0);
                    u32::from(ip) & mask == u32::from(net) & mask
                }
                (IpAddr::V6(ip), IpAddr::V6(net)) => {
                    let mask = u128::MAX.checked_shl(128 - u32::from(len)).unwrap_or(0);
                    u128::from(ip) & mask == u128::from(net) & mask
                }
                _ => false,
            }
        }
        let v4: Vec<_> = FENCE_V4.iter().map(|r| parse(r)).collect();
        let fenced = |ip: IpAddr| v4.iter().chain(FENCE_V6.iter().map(|r| parse(r)).collect::<Vec<_>>().iter()).any(|r| within(ip, *r));
        // Every /24 that blocked() treats as a whole, at its first, a middle and its last address: the same answer.
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for c in [0u8, 2, 99, 100, 113, 255] {
                    for d in [0u8, 77, 255] {
                        let ip = IpAddr::V4(Ipv4Addr::new(a, b, c, d));
                        assert_eq!(blocked(ip), fenced(ip), "{ip}");
                    }
                }
            }
        }
        // IPv6: what blocked() refuses is fenced, and the fence goes past it only in its NAT64 and 6to4 wholes.
        for text in [
            "::", "::1", "::ffff:10.0.0.1", "::ffff:0:10.0.0.1", "64:ff9b::10.0.0.1", "64:ff9b:1::1", "2002:a00:1::",
            "2001::1", "2001:db8::1", "100::1", "fd00::1", "fe80::1", "fec0::1", "ff02::1",
        ] {
            assert!(blocked(ip(text)) && fenced(ip(text)), "{text}");
        }
        for text in ["2606:4700::1111", "2a00:1450:4001::200e", "2001:4860:4860::8888"] {
            assert!(!blocked(ip(text)) && !fenced(ip(text)), "{text}");
        }
        for text in ["64:ff9b::808:808", "2002:808:808::"] {
            assert!(!blocked(ip(text)) && fenced(ip(text)), "{text}");
        }
    }

    #[test]
    fn public_addresses_go_through() {
        for text in ["104.244.42.1", "8.8.8.8", "2606:4700::1111", "::ffff:8.8.8.8", "2a03:2880:f12f::1", "64:ff9b::808:808", "2002:808:808::1"] {
            assert!(!blocked(ip(text)), "{text}");
        }
    }

    #[test]
    fn a_name_with_any_private_address_is_refused() {
        let public = SocketAddr::new(ip("8.8.8.8"), 443);
        let private = SocketAddr::new(ip("10.0.0.1"), 443);
        assert_eq!(checked(vec![public, private], "x").map_err(|e| e.0), Err(Code::Refused));
        assert_eq!(checked(vec![], "x").map_err(|e| e.0), Err(Code::Failed));
        assert_eq!(checked(vec![public], "x").map_err(|e| e.0), Ok(vec![public]));
    }

    #[test]
    fn each_address_gets_its_share_of_the_wait_so_one_that_never_answers_leaves_the_others_their_turn() {
        assert_eq!(share(Duration::from_secs(20), 1), Duration::from_secs(20));
        assert_eq!(share(Duration::from_secs(21), 3), Duration::from_secs(7));
        assert_eq!(share(Duration::from_secs(5), 0), Duration::from_secs(5));
        // Two that never answer and one that does: the third still has its turn within the whole wait.
        let (first, second) = (share(DIAL_TIMEOUT, 3), share(DIAL_TIMEOUT - share(DIAL_TIMEOUT, 3), 2));
        assert!(first + second < DIAL_TIMEOUT);
    }

    #[tokio::test]
    async fn other_ports_this_machine_and_private_addresses_are_refused_before_any_connection() {
        for (host, port) in [("example.com", 22), ("localhost", 443), ("a.localhost", 80), ("127.0.0.1", 443), ("[::1]", 443), ("192.168.1.1", 80)] {
            assert_eq!(dial(host, port).await.map(|_| ()).map_err(|e| e.0), Err(Code::Refused), "{host}:{port}");
        }
    }
}
