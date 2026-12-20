//! Requests to services outside the server on a person's behalf: remote MCP servers, their sign-in servers, Gmail
//! and the origins of vault keys.
//!
//! Redirects are never followed, so a token sent to one address is never carried to another. Only the server's
//! owner may reach the loopback address, the local network and other private addresses: anyone else could
//! otherwise make the server read services that only it can reach. The address is checked on every connection
//! the request makes, after the name is resolved, so a name that resolves to a public address at first and a
//! private one later is still refused. An error never carries the address, which may hold a secret.

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/// The longest any one request to another service takes.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The two clients: one that reaches public addresses only, and one that reaches any.
pub struct Outbound {
    public: reqwest::Client,
    any: reqwest::Client,
}

impl Outbound {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Outbound { public: build(true, &[])?, any: build(false, &[])? })
    }

    /// A client like [`Outbound::client`] that also trusts the authorities in `pem`, for one connection whose server
    /// a company's own authority signed. A verifier that cannot add them to the usual ones trusts them alone.
    pub fn with_authority(pem: &str, private_allowed: bool) -> anyhow::Result<reqwest::Client> {
        let certs = authorities(pem)?;
        build(!private_allowed, &certs).or_else(|_| build_only(!private_allowed, certs))
    }
}

/// The certificates of a PEM bundle, or why it is not one.
pub fn authorities(pem: &str) -> anyhow::Result<Vec<reqwest::Certificate>> {
    let certs = reqwest::Certificate::from_pem_bundle(pem.as_bytes()).map_err(|_| anyhow::anyhow!("not a PEM certificate"))?;
    anyhow::ensure!(!certs.is_empty(), "no certificate in it");
    Ok(certs)
}

fn builder(public: bool) -> reqwest::ClientBuilder {
    let b = reqwest::Client::builder()
                .timeout(TIMEOUT)
                .connect_timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                // A proxy would resolve the name itself and pass by the check below.
                .no_proxy()
                .user_agent(concat!("openrustbot/", env!("CARGO_PKG_VERSION")));
    if public { b.dns_resolver(Arc::new(PublicOnly)) } else { b }
}

fn build(public: bool, extra: &[reqwest::Certificate]) -> reqwest::Result<reqwest::Client> {
    let b = builder(public);
    if extra.is_empty() { b.build() } else { b.tls_certs_merge(extra.to_vec()).build() }
}

fn build_only(public: bool, only: Vec<reqwest::Certificate>) -> anyhow::Result<reqwest::Client> {
    Ok(builder(public).tls_certs_only(only).build()?)
}

impl Outbound {
    /// The client for a request made for a person: the owner may reach private addresses, nobody else may.
    pub fn client(&self, private_allowed: bool) -> &reqwest::Client {
        if private_allowed { &self.any } else { &self.public }
    }

    /// Checks an address before a request: http or https, and when private addresses are not allowed, a host that
    /// is not a private address written as such (a name is checked when it is resolved).
    pub fn check(url: &reqwest::Url, private_allowed: bool) -> Result<(), &'static str> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("only http and https addresses are reached");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("an address with a user name or password in it is not used");
        }
        if private_allowed {
            return Ok(());
        }
        match url.host() {
            Some(url::Host::Ipv4(ip)) if !is_public(IpAddr::V4(ip)) => Err("a private address is reached only by the server's owner"),
            Some(url::Host::Ipv6(ip)) if !is_public(IpAddr::V6(ip)) => Err("a private address is reached only by the server's owner"),
            Some(url::Host::Domain(d)) if d.eq_ignore_ascii_case("localhost") || d.ends_with(".localhost") => {
                Err("a private address is reached only by the server's owner")
            }
            Some(_) => Ok(()),
            None => Err("the address has no host"),
        }
    }
}

/// Why a request failed, without its address: for a connection that could not be made, what stood in its way.
pub fn why(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut text = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(s) = source {
        text = format!("{text}: {s}");
        source = s.source();
    }
    if e.is_timeout() {
        return "it did not answer in time".into();
    }
    if e.is_connect() {
        return connect_cause(&text).unwrap_or("it cannot be reached").into();
    }
    text
}

/// What kept a connection from being made, read from the words of its error and their causes.
fn connect_cause(chain: &str) -> Option<&'static str> {
    let lower = chain.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));
    Some(if has(&["no public address"]) {
        "the name resolves to no public address; only the server's owner may reach private ones"
    } else if has(&["dns error", "failed to lookup address", "nodename nor servname", "name or service not known", "no such host"]) {
        "its name could not be looked up; check the address and this computer's network"
    } else if has(&["certificate", "unknown issuer", "handshake", "tls", "ssl"]) {
        "a secure connection to it could not be set up; its certificate may not be trusted on this computer, or a proxy looks inside secure connections"
    } else if has(&["proxy"]) {
        "the proxy in between refused the connection"
    } else if has(&["connection refused"]) {
        "it refused the connection; nothing answers at that address"
    } else if has(&["network is unreachable", "no route to host", "host is down"]) {
        "this computer has no network route to it"
    } else if has(&["timed out"]) {
        "it did not answer in time"
    } else {
        return None;
    })
}

/// Resolves names to public addresses only.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let public: Vec<SocketAddr> = found.into_iter().filter(|a| is_public(a.ip())).collect();
            if public.is_empty() {
                return Err("the name resolves to no public address; only the server's owner may reach private ones".into());
            }
            let addrs: Addrs = Box::new(public.into_iter());
            Ok(addrs)
        })
    }
}

/// Whether an address is on the public internet: not loopback, the local network, link-local, shared, documentation,
/// multicast or otherwise reserved.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_unspecified()
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_multicast()
                || o[0] == 0
                // Shared address space (carrier NAT) and the benchmarking and reserved ranges.
                || (o[0] == 100 && (o[1] & 0xc0) == 64)
                || (o[0] == 198 && (o[1] & 0xfe) == 18)
                || o[0] >= 240
                || (o[0] == 192 && o[1] == 0 && o[2] == 0))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            let v4_at = |hi: u16, lo: u16| std::net::Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
            // The IPv4-compatible form (`::a.b.c.d`) and 6to4 (`2002:aabb:ccdd::/48`) carry an IPv4 address too, and
            // reach it where they are still routed.
            if s.get(..6).is_some_and(|z| z.iter().all(|x| *x == 0)) && !v6.is_unspecified() && !v6.is_loopback() {
                return is_public(IpAddr::V4(v4_at(s[6], s[7])));
            }
            if s[0] == 0x2002 && !is_public(IpAddr::V4(v4_at(s[1], s[2]))) {
                return false;
            }
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                // Unique local (fc00::/7) and link-local (fe80::/10).
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                // Site-local (fec0::/10), deprecated but still a local network's where used.
                || (s[0] & 0xffc0) == 0xfec0
                // Documentation.
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                // The NAT64 form of an IPv4 address is judged by it (the mapped form is above).
                || (s[0] == 0x0064 && s[1] == 0xff9b && !is_public(IpAddr::V4(std::net::Ipv4Addr::new(
                    (s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8)))))
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn what_kept_a_connection_from_being_made_is_said() {
        let cause = |chain: &str| connect_cause(chain);
        assert!(cause("error sending request: client error (Connect): dns error: failed to lookup address information: nodename nor servname provided").unwrap().contains("name could not be looked up"));
        assert!(cause("error sending request: client error (Connect): invalid peer certificate: UnknownIssuer").unwrap().contains("certificate"));
        assert!(cause("error sending request: client error (Connect): tcp connect error: Connection refused (os error 61)").unwrap().contains("refused the connection"));
        assert!(cause("error sending request: client error (Connect): Network is unreachable (os error 51)").unwrap().contains("no network route"));
        assert_eq!(cause("error sending request: client error (Connect)"), None);
        assert!(cause("error sending request: dns error: the name resolves to no public address; only the server's owner may reach private ones").unwrap().starts_with("the name resolves to no public address"));
    }

    use super::*;

    #[test]
    fn private_addresses_are_told_from_public_ones() {
        for ip in ["127.0.0.1", "10.1.2.3", "192.168.1.1", "172.16.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:127.0.0.1", "64:ff9b::a00:1", "::127.0.0.1", "::10.0.0.1", "2002:7f00:1::1", "2002:a9fe:a9fe::", "fec0::1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip} is private");
        }
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111", "64:ff9b::808:808", "::8.8.8.8", "2002:808:808::1"] {
            assert!(is_public(ip.parse().unwrap()), "{ip} is public");
        }
    }

    #[test]
    fn an_address_is_checked_before_it_is_resolved() {
        let check = |u: &str, private| Outbound::check(&u.parse().unwrap(), private);
        assert!(check("https://example.com/mcp", false).is_ok());
        assert!(check("http://127.0.0.1:8080/mcp", false).is_err());
        assert!(check("http://[::1]/mcp", false).is_err());
        assert!(check("http://localhost/mcp", false).is_err());
        assert!(check("http://127.0.0.1:8080/mcp", true).is_ok());
        assert!(check("file:///etc/passwd", true).is_err());
        assert!(check("https://user:pw@example.com/", true).is_err());
    }
}
