//! Keeps the bots' computers to the public internet. A sandbox's network is pasta's, which opens a real connection
//! here, in this service's own network, for each one the sandbox makes; nothing in between looks at where it goes, so
//! a command in the sandbox could reach the server's own network, a home or office network, or a cloud's metadata
//! address. The filter is put where those connections leave, outside the sandbox: inside, the bot is root of its own
//! network and could take a rule away.
//!
//! In the image, `fence` puts an nftables table on the container's network as root and the entry script then drops
//! to the service's user with no capability left (docker/computer-entry.sh). On a server without Docker, install.sh
//! writes what `fence --systemd` prints into the service's unit, a filter systemd keeps on every process of it.
//!
//! The ranges are the ones the browser's way out refuses (`egress::public`). Loopback goes on: the browser's door and
//! Docker's name server are there. So does a name server `/etc/resolv.conf` names on a private address, as pasta asks
//! it for the sandbox, and the sandbox's own name server address, which pasta answers itself.

use std::io::Write;
use std::net::IpAddr;
use std::process::{Command, Stdio};

use anyhow::{Context, bail};
use egress::public::{FENCE_V4, FENCE_V6, blocked};

/// The nftables table's name; putting it again replaces the one there.
const TABLE: &str = "openrustbot_fence";

/// The name servers in a resolv.conf that the fence would keep out without an exception: those on a private address.
pub fn private_name_servers(resolv: &str) -> Vec<IpAddr> {
    resolv
        .lines()
        .filter_map(|l| l.trim().strip_prefix("nameserver"))
        .filter_map(|rest| rest.trim().split(['%', ' ', '\t']).next()?.parse::<IpAddr>().ok())
        .filter(|ip| blocked(*ip) && !ip.is_loopback())
        .collect()
}

/// The nftables rules: loopback, the name servers and IPv6's own neighbour discovery (link-local and multicast, which
/// the fence holds) go on, the fenced ranges are refused at once, the rest goes on.
pub fn nft_rules(servers: &[IpAddr]) -> String {
    let mut out = format!("table inet {TABLE}\ndelete table inet {TABLE}\ntable inet {TABLE} {{\n");
    out.push_str("  chain out {\n    type filter hook output priority 0; policy accept;\n    oifname \"lo\" accept\n");
    out.push_str("    icmpv6 type { nd-router-solicit, nd-neighbor-solicit, nd-neighbor-advert, mld2-listener-report } accept\n");
    for ip in servers {
        let family = if ip.is_ipv4() { "ip" } else { "ip6" };
        out.push_str(&format!("    {family} daddr {ip} udp dport 53 accept\n    {family} daddr {ip} tcp dport 53 accept\n"));
    }
    out.push_str(&format!("    ip daddr {{ {} }} reject\n", FENCE_V4.join(", ")));
    out.push_str(&format!("    ip6 daddr {{ {} }} reject\n", FENCE_V6.join(", ")));
    out.push_str("  }\n}\n");
    out
}

/// The lines for the service's systemd unit. systemd lets through what `IPAddressAllow=` names even inside a denied
/// range; its filter sees the sandboxes' own sockets too, so their name server address is let through as well.
pub fn systemd_lines(servers: &[IpAddr]) -> String {
    let mut allow = vec!["localhost".to_owned(), crate::sandbox::DNS.to_owned()];
    allow.extend(servers.iter().map(IpAddr::to_string));
    format!("IPAddressDeny={} {}\nIPAddressAllow={}\n", FENCE_V4.join(" "), FENCE_V6.join(" "), allow.join(" "))
}

/// `openrustbot-computer fence [--systemd]`: puts the filter on this network, or prints the unit's lines.
pub fn run(args: &[String]) -> i32 {
    let resolv = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let servers = private_name_servers(&resolv);
    match args.first().map(String::as_str) {
        Some("--systemd") => {
            print!("{}", systemd_lines(&servers));
            0
        }
        None => match apply(&nft_rules(&servers)) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("orb-computer: the bots' computers would reach private networks, so the service does not start: {e:#}");
                1
            }
        },
        Some(other) => {
            eprintln!("usage: openrustbot-computer fence [--systemd] (not {other})");
            2
        }
    }
}

fn apply(rules: &str) -> anyhow::Result<()> {
    let mut nft = Command::new("nft").args(["-f", "-"]).stdin(Stdio::piped()).spawn().context("nft cannot be started")?;
    nft.stdin.take().context("nft has no input")?.write_all(rules.as_bytes()).context("the rules cannot be given to nft")?;
    let status = nft.wait().context("nft did not finish")?;
    if !status.success() {
        bail!("nft refused the rules ({status})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_name_servers_need_an_exception() {
        let resolv = "# Generated\nnameserver 127.0.0.11\nnameserver 10.0.0.2\nnameserver 1.1.1.1\nnameserver fe80::1%eth0\noptions ndots:0\n";
        let servers = private_name_servers(resolv);
        assert_eq!(servers, ["10.0.0.2".parse::<IpAddr>().unwrap(), "fe80::1".parse().unwrap()]);
    }

    #[test]
    fn the_rules_let_loopback_and_name_servers_through_before_they_refuse_the_ranges() {
        let rules = nft_rules(&["10.0.0.2".parse().unwrap()]);
        let at = |s: &str| rules.find(s).unwrap_or_else(|| panic!("{s} not in {rules}"));
        assert!(at("oifname \"lo\" accept") < at("ip daddr 10.0.0.2 udp dport 53 accept"));
        assert!(at("ip daddr 10.0.0.2 tcp dport 53 accept") < at("ip daddr { 0.0.0.0/8, 10.0.0.0/8,"));
        assert!(at("nd-neighbor-solicit") < at("ip6 daddr { ::/96,"));
        assert!(rules.contains("169.254.0.0/16") && rules.contains("ip6 daddr { ::/96,") && rules.contains("fc00::/7"));
        // Put again, it replaces the table rather than adding a second copy of each rule.
        assert!(rules.starts_with("table inet openrustbot_fence\ndelete table inet openrustbot_fence\n"));
    }

    #[test]
    fn the_unit_lets_through_loopback_the_sandboxes_name_server_and_a_private_one() {
        let lines = systemd_lines(&["192.168.1.1".parse().unwrap()]);
        assert!(lines.starts_with("IPAddressDeny=0.0.0.0/8 10.0.0.0/8 "), "{lines}");
        assert!(lines.contains(" fc00::/7 "), "{lines}");
        assert!(lines.ends_with("IPAddressAllow=localhost 169.254.1.53 192.168.1.1\n"), "{lines}");
    }
}
